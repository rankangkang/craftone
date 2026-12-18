//! Independent Edit panel views: display models in, typed actions and no engine.
use super::import_forms::setup;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, Vec2, accesskit::Role, vec2};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};
use lightcraft_workspace_api::{
    PhotoRef,
    channel_mixer::{Action as ChannelMixerAction, ChannelMixer, Output},
    color::Color,
    edit::{Parameter, Ramp, Scalar},
    editor::{Action as EditorAction, Editor, Row},
    header::{Action as HeaderAction, Header, QUICK_ROWS, QuickDevelop, QuickView},
    light::{Action as LightAction, Light, SDR_FIRST_ROW},
    white_balance::{Action as WhiteBalanceAction, TemperatureScale, WbMode, WhiteBalance},
    zones::{Action as ZoneAction, Zones},
};
use lightcraft_workspace_ui::{
    basic::{self, Scope},
    channel_mixer, color, editor, header,
    labels::Labels,
    light,
    registry::{self, WidgetHit},
    white_balance, zones,
};

const PHOTO: PhotoRef = PhotoRef { library: 9, id: 42 };
const OTHER: PhotoRef = PhotoRef { library: 9, id: 43 };

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pass {
    Real,
    Sizing,
    Measure,
}

trait Recorded {
    fn record(&mut self, rects: Vec<(String, Rect)>, hits: Vec<(String, WidgetHit)>);
    fn rects(&self) -> &[(String, Rect)];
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

fn rect<S: Recorded>(s: &S, name: &str) -> Rect {
    s.rects()
        .iter()
        .find(|(id, _)| id == name)
        .map(|(_, rect)| *rect)
        .unwrap_or_else(|| panic!("missing rect {name}; have {:?}", s.rects().iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>()))
}

fn has<S: Recorded>(s: &S, name: &str) -> bool {
    s.rects().iter().any(|(id, _)| id == name)
}

fn button<S>(h: &mut Harness<'_, S>, at: Pos2, down: bool) {
    h.event(Event::PointerMoved(at));
    h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: down, modifiers: Modifiers::NONE });
    h.run_steps(2);
}

fn click_at<S>(h: &mut Harness<'_, S>, at: Pos2) {
    button(h, at, true);
    button(h, at, false);
    h.run_steps(1);
}

fn click<S: Recorded>(h: &mut Harness<'_, S>, name: &str) {
    let at = rect(h.state(), name).center();
    click_at(h, at);
}

fn painted_text(shape: &egui::Shape, out: &mut Vec<String>) {
    match shape {
        egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
        egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| painted_text(s, out)),
        _ => {}
    }
}

fn painted<S>(h: &Harness<'_, S>) -> Vec<String> {
    let mut out = Vec::new();
    for clipped in &h.output().shapes {
        painted_text(&clipped.shape, &mut out);
    }
    out
}

fn scalar(id: &'static str, label: &'static str, value: f64, default: f64, (min, max): (f64, f64), step: f64, position: f64) -> Scalar {
    Scalar {
        parameter: Parameter { id, value, default, min, max, step, position, enabled: true },
        label,
        id: None,
        spoken: None,
        shown: format!("{value:.0}"),
        ramp: Ramp::Plain,
    }
}

fn header_model(workspace_controls: bool) -> Header {
    Header {
        photo: PHOTO,
        workspace_controls,
        bw: false,
        hdr: false,
        camera: Some("Synthetic Camera Co Synthetic Model".into()),
        preview_only: None,
        auto_sync: None,
        quick: None,
        profile_amount: None,
        camera_local_tone: None,
    }
}

fn empty_tips() -> [[String; 4]; 9] {
    std::array::from_fn(|_| std::array::from_fn(|_| String::new()))
}

struct HeaderState {
    model: Header,
    labels: Labels,
    pass: Pass,
    actions: Vec<HeaderAction>,
    rects: Vec<(String, Rect)>,
    hits: Vec<(String, WidgetHit)>,
}

impl Recorded for HeaderState {
    fn record(&mut self, rects: Vec<(String, Rect)>, hits: Vec<(String, WidgetHit)>) {
        self.rects = rects;
        self.hits = hits;
    }
    fn rects(&self) -> &[(String, Rect)] {
        &self.rects
    }
}

impl HeaderState {
    fn new(model: Header) -> Self {
        Self { model, labels: Labels::default(), pass: Pass::Real, actions: Vec::new(), rects: Vec::new(), hits: Vec::new() }
    }
    fn take(&mut self) -> Vec<HeaderAction> {
        std::mem::take(&mut self.actions)
    }
}

#[test]
fn workspace_and_standard_headers_keep_ids_actions_and_camera_line_boundaries() {
    let mut h = harness(vec2(460., 320.), HeaderState::new(header_model(true)), |ui, s| {
        let tips = empty_tips();
        let text = header::Text { reset_tip: "Reset all edits", preview_body: "", quick_tips: &tips };
        let pass = s.pass;
        let mut actions = Vec::new();
        run_pass(ui, pass, false, |ui| actions.extend(header::show(ui, &s.model, &text, &s.labels)));
        s.actions.extend(actions);
    });
    h.run_steps(3);
    assert!(has(h.state(), "button:treatment-color") && has(h.state(), "button:treatment-bw"));
    assert!(has(h.state(), "button:auto") && has(h.state(), "button:hdr"));
    assert!(!has(h.state(), "button:reset"), "workspace header has no Quiet Reset");
    assert!(!has(h.state(), "edit:camera"), "workspace header omits the camera line");
    h.get_by_role_and_label(Role::Button, "Color");
    h.get_by_role_and_label(Role::Button, "B&W");
    h.get_by_role_and_label(Role::Button, "Auto");
    h.get_by_role_and_label(Role::Button, "HDR");

    click(&mut h, "button:treatment-bw");
    assert_eq!(h.state_mut().take(), [HeaderAction::SetTreatment { photo: PHOTO, bw: true }]);
    click(&mut h, "button:auto");
    assert_eq!(h.state_mut().take(), [HeaderAction::Auto { photo: PHOTO, preserve: true }]);
    click(&mut h, "button:hdr");
    assert_eq!(h.state_mut().take(), [HeaderAction::Hdr { photo: PHOTO, enabled: true }]);
    h.get_by_role_and_label(Role::Button, "Auto").focus();
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state_mut().take(), [HeaderAction::Auto { photo: PHOTO, preserve: true }]);

    // Cross-context press isolation: a press begun for one photo cannot activate another's button.
    let at = rect(h.state(), "button:hdr").center();
    button(&mut h, at, true);
    h.state_mut().model.photo = OTHER;
    h.run_steps(2);
    assert!(h.state().hits.iter().any(|(id, _)| id == "button:hdr"));
    button(&mut h, at, false);
    h.run_steps(1);
    assert!(h.state_mut().take().is_empty());

    // Standard LightCraft header: camera line, B&W button and right-aligned Quiet Reset.
    h.state_mut().model.workspace_controls = false;
    h.state_mut().pass = Pass::Real;
    h.run_steps(3);
    assert!(has(h.state(), "edit:camera"));
    assert!(has(h.state(), "button:bw") && has(h.state(), "button:reset"));
    assert!(!has(h.state(), "button:treatment-bw"));
    h.get_by_label("Synthetic Camera Co Synthetic Model");
    h.get_by_role_and_label(Role::Button, "Reset");
    click(&mut h, "button:bw");
    assert_eq!(h.state_mut().take(), [HeaderAction::SetTreatment { photo: OTHER, bw: true }]);
    click(&mut h, "button:reset");
    assert_eq!(h.state_mut().take(), [HeaderAction::Reset { photo: OTHER }]);

    // Measurement passes never mount controls or publish targets.
    for pass in [Pass::Sizing, Pass::Measure] {
        h.state_mut().pass = pass;
        h.run_steps(2);
        assert!(h.state().rects.is_empty() && h.state().hits.is_empty(), "{pass:?} published targets");
        assert!(h.state_mut().take().is_empty());
    }
    h.state_mut().pass = Pass::Real;
    h.run_steps(2);
    assert!(has(h.state(), "button:auto"));
}

#[test]
fn standard_header_wraps_long_translations_and_keeps_reset_inside_narrow_panels() {
    let sets: [(&str, [&str; 4]); 7] = [
        ("German", ["Auto", "S/W", "HDR", "Zurücksetzen"]),
        ("Finnish", ["Automaattinen", "Mustavalkoinen", "HDR", "Nollaa kaikki"]),
        ("Japanese", ["自動", "白黒", "HDR", "リセット"]),
        ("Chinese", ["自动", "黑白", "HDR", "重置"]),
        ("Russian", ["Авто", "Ч/Б", "HDR", "Сбросить всё"]),
        ("Long", ["Auto", "B&W", "HDR", "Reset all adjustments to their defaults"]),
        ("English", ["Auto", "B&W", "HDR", "Reset"]),
    ];
    for width in [200.0f32, 222.0, 260.0, 400.0] {
        for (language, labels) in sets {
            let labels = Labels::new(["Auto", "B&W", "HDR", "Reset"].into_iter().zip(labels.map(str::to_owned)));
            let state = WrapState { labels, clicks: Vec::new(), rects: Vec::new(), hits: Vec::new(), right: 0.0 };
            let mut h = harness(vec2(width, 180.), state, |ui, s| {
                s.right = ui.max_rect().right();
                let clicks = header::standard_buttons(ui, false, false, "Reset all edits", &s.labels, PHOTO);
                if clicks.auto {
                    s.clicks.push(HeaderAction::Auto { photo: PHOTO, preserve: false });
                }
                if clicks.bw {
                    s.clicks.push(HeaderAction::SetTreatment { photo: PHOTO, bw: true });
                }
                if clicks.hdr {
                    s.clicks.push(HeaderAction::Hdr { photo: PHOTO, enabled: true });
                }
                if clicks.reset {
                    s.clicks.push(HeaderAction::Reset { photo: PHOTO });
                }
            });
            h.run_steps(3);
            let buttons = ["button:auto", "button:bw", "button:hdr", "button:reset"].map(|id| rect(h.state(), id));
            let right = h.state().right;
            assert!(right <= width + 0.5, "{language} {width}: content edge {right} exceeds viewport");
            for (i, a) in buttons.iter().enumerate() {
                assert!(a.right() <= right + 0.5, "{language} {width}: button {i} past the edge {right}: {a:?}");
                for b in &buttons[i + 1..] {
                    assert!(!a.intersects(b.shrink(0.5)), "{language} {width}: {a:?} overlaps {b:?}");
                }
            }
            let [_, _, _, reset] = buttons;
            assert!((reset.right() - right).abs() < 0.5, "{language} {width}: Reset is right-aligned to {right}: {reset:?}");
            if language == "Long" && width == 200.0 {
                assert!(reset.top() > buttons[2].top(), "the long Reset label starts a new row");
            }
            let reset_label = h.state().labels.text("Reset").to_owned();
            h.get_by_role_and_label(Role::Button, &reset_label).focus();
            h.run_steps(2);
            h.key_press(Key::Enter);
            h.run_steps(2);
            assert_eq!(h.state().clicks, [HeaderAction::Reset { photo: PHOTO }], "{language} {width}");
        }
    }
}

struct WrapState {
    labels: Labels,
    clicks: Vec<HeaderAction>,
    rects: Vec<(String, Rect)>,
    hits: Vec<(String, WidgetHit)>,
    right: f32,
}

impl Recorded for WrapState {
    fn record(&mut self, rects: Vec<(String, Rect)>, hits: Vec<(String, WidgetHit)>) {
        self.rects = rects;
        self.hits = hits;
    }
    fn rects(&self) -> &[(String, Rect)] {
        &self.rects
    }
}

#[test]
fn preview_only_and_auto_sync_notices_emit_photo_scoped_actions() {
    struct NoticeState {
        model: Header,
        pass: Pass,
        actions: Vec<HeaderAction>,
        rects: Vec<(String, Rect)>,
        hits: Vec<(String, WidgetHit)>,
    }
    impl Recorded for NoticeState {
        fn record(&mut self, rects: Vec<(String, Rect)>, hits: Vec<(String, WidgetHit)>) {
            self.rects = rects;
            self.hits = hits;
        }
        fn rects(&self) -> &[(String, Rect)] {
            &self.rects
        }
    }
    let mut model = header_model(true);
    model.preview_only = Some("Cr3 files are not decoded yet".into());
    model.auto_sync = Some(3);
    let mut h =
        harness(vec2(460., 360.), NoticeState { model, pass: Pass::Real, actions: Vec::new(), rects: Vec::new(), hits: Vec::new() }, |ui, s| {
            let tips = empty_tips();
            let text = header::Text { reset_tip: "", preview_body: "Editing the camera's embedded JPEG.", quick_tips: &tips };
            let pass = s.pass;
            let mut actions = Vec::new();
            run_pass(ui, pass, false, |ui| {
                if let Some(action) = header::preview_only(ui, &s.model, &text, &Labels::default()) {
                    actions.push(action);
                }
                if let Some(action) = header::auto_sync(ui, &s.model, &Labels::default()) {
                    actions.push(action);
                }
            });
            s.actions.extend(actions);
        });
    h.run_steps(3);
    assert!(has(h.state(), "notice:previewOnly:edit"));
    assert!(has(h.state(), "button:reloadPreviewOnly:edit"));
    assert!(has(h.state(), "button:autoSyncOff"));
    h.get_by_label("Preview only: editing the camera's embedded JPEG");
    h.get_by_label("Auto Sync: edits apply to 3 photos");
    h.get_by_role_and_label(Role::Button, "Reload from Disk");
    h.get_by_role_and_label(Role::Button, "Turn Off");

    click(&mut h, "button:reloadPreviewOnly:edit");
    assert_eq!(h.state_mut().actions, [HeaderAction::Reload { photo: PHOTO }]);
    h.state_mut().actions.clear();
    click(&mut h, "button:autoSyncOff");
    assert_eq!(h.state_mut().actions, [HeaderAction::AutoSync { photo: PHOTO, on: false }]);
    h.state_mut().actions.clear();

    // A held press from one photo cannot activate the reload button of the next photo.
    let at = rect(h.state(), "button:reloadPreviewOnly:edit").center();
    button(&mut h, at, true);
    h.state_mut().model.photo = OTHER;
    h.run_steps(2);
    button(&mut h, at, false);
    h.run_steps(1);
    assert!(h.state().actions.is_empty());

    // Auto Sync's Turn Off action is scoped to the photo it was shown for too.
    h.state_mut().model.photo = PHOTO;
    h.run_steps(2);
    let at = rect(h.state(), "button:autoSyncOff").center();
    button(&mut h, at, true);
    h.state_mut().model.photo = OTHER;
    h.run_steps(2);
    button(&mut h, at, false);
    h.run_steps(1);
    assert!(h.state().actions.is_empty(), "a held Turn Off press crossed photos");

    // Measurement and sizing passes publish no controls and cannot replay an old press.
    let targets: Vec<Pos2> = ["button:reloadPreviewOnly:edit", "button:autoSyncOff"].iter().map(|id| rect(h.state(), id).center()).collect();
    for pass in [Pass::Sizing, Pass::Measure] {
        h.state_mut().pass = pass;
        h.run_steps(2);
        assert!(h.state().rects.is_empty() && h.state().hits.is_empty(), "{pass:?} published notice controls");
        for at in &targets {
            button(&mut h, *at, true);
            button(&mut h, *at, false);
        }
        h.run_steps(1);
        assert!(h.state_mut().actions.is_empty(), "{pass:?} emitted a notice action");
    }
    h.state_mut().pass = Pass::Real;
    h.run_steps(2);
    assert!(has(h.state(), "button:reloadPreviewOnly:edit") && has(h.state(), "button:autoSyncOff"));
}

#[test]
fn quick_develop_renders_36_arrows_and_isolates_context_and_measurement() {
    struct QuickState {
        model: Header,
        pass: Pass,
        actions: Vec<HeaderAction>,
        rects: Vec<(String, Rect)>,
        hits: Vec<(String, WidgetHit)>,
    }
    impl Recorded for QuickState {
        fn record(&mut self, rects: Vec<(String, Rect)>, hits: Vec<(String, WidgetHit)>) {
            self.rects = rects;
            self.hits = hits;
        }
        fn rects(&self) -> &[(String, Rect)] {
            &self.rects
        }
    }
    fn model(owner: u64) -> Header {
        let mut model = header_model(true);
        model.quick = Some(QuickDevelop { photo: PHOTO, owner, view: QuickView::PhotoGrid, selected: 3, rows: QUICK_ROWS });
        model
    }
    let mut h = harness(
        vec2(460., 760.),
        QuickState { model: model(77), pass: Pass::Real, actions: Vec::new(), rects: Vec::new(), hits: Vec::new() },
        |ui, s| {
            let tips = empty_tips();
            let text = header::Text { reset_tip: "", preview_body: "", quick_tips: &tips };
            let pass = s.pass;
            let mut actions = Vec::new();
            run_pass(ui, pass, false, |ui| {
                if let Some(quick) = &s.model.quick {
                    actions.extend(header::quick_develop(ui, quick, &text, &Labels::default()));
                }
            });
            s.actions.extend(actions);
        },
    );
    h.run_steps(3);
    let arrows = ["◀◀", "◀", "▶", "▶▶"];
    for row in QUICK_ROWS {
        for arrow in arrows {
            assert!(has(h.state(), &format!("button:quick-{}-{arrow}", row.control)), "{} {arrow}", row.control);
        }
    }
    assert_eq!(h.state().hits.len(), 36, "nine rows of four arrows");
    h.get_by_label("Quick Develop · 3 photos");
    h.get_by_role_and_label(Role::Button, "Exposure +1 on every selected photo");
    h.get_by_role_and_label(Role::Button, "Temp -500 on every selected photo");

    click(&mut h, "button:quick-light.exposure-▶▶");
    assert_eq!(
        h.state_mut().actions,
        [HeaderAction::QuickAdjust { photo: PHOTO, owner: 77, view: QuickView::PhotoGrid, control: "light.exposure", delta: 1.0 }]
    );
    h.state_mut().actions.clear();
    h.get_by_role_and_label(Role::Button, "Exposure -1 on every selected photo").focus();
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(
        h.state_mut().actions,
        [HeaderAction::QuickAdjust { photo: PHOTO, owner: 77, view: QuickView::PhotoGrid, control: "light.exposure", delta: -1.0 }]
    );
    h.state_mut().actions.clear();

    // Cross-context: changing the owner hash or the photo while held never releases on the new arrow.
    for mutate in [0, 1] {
        let at = rect(h.state(), "button:quick-light.blacks-◀").center();
        button(&mut h, at, true);
        let quick = h.state_mut().model.quick.as_mut().unwrap();
        if mutate == 0 {
            quick.owner = 78;
        } else {
            quick.photo = OTHER;
            quick.owner = 79;
        }
        h.run_steps(2);
        button(&mut h, at, false);
        h.run_steps(1);
        assert!(h.state_mut().actions.is_empty(), "held press crossed a Quick Develop context boundary");
    }

    // Measurement and sizing passes publish no targets and emit nothing on the old coordinates.
    let targets: Vec<Pos2> = ["button:quick-light.exposure-▶", "button:quick-wb.temp-◀◀"].iter().map(|id| rect(h.state(), id).center()).collect();
    for pass in [Pass::Sizing, Pass::Measure] {
        h.state_mut().pass = pass;
        h.run_steps(2);
        assert!(h.state().rects.is_empty() && h.state().hits.is_empty(), "{pass:?} published Quick Develop targets");
        for at in &targets {
            button(&mut h, *at, true);
            button(&mut h, *at, false);
        }
        h.run_steps(1);
        assert!(h.state_mut().actions.is_empty(), "{pass:?} emitted a Quick Develop action");
    }
    h.state_mut().pass = Pass::Real;
    h.run_steps(3);
    assert!(has(h.state(), "button:quick-light.exposure-▶▶"));
    assert!(h.state_mut().actions.is_empty(), "no measured press replayed on a real pass");
}

#[test]
fn camera_local_tone_and_profile_amount_are_photo_scoped_and_measurement_pure() {
    struct ProfileState {
        model: Header,
        scope: Scope,
        pass: Pass,
        actions: Vec<HeaderAction>,
        rects: Vec<(String, Rect)>,
        hits: Vec<(String, WidgetHit)>,
    }
    impl Recorded for ProfileState {
        fn record(&mut self, rects: Vec<(String, Rect)>, hits: Vec<(String, WidgetHit)>) {
            self.rects = rects;
            self.hits = hits;
        }
        fn rects(&self) -> &[(String, Rect)] {
            &self.rects
        }
    }
    let mut model = header_model(false);
    model.profile_amount = Some(scalar("profile.amount", "Amount", 37.0, 100.0, (0.0, 100.0), 1.0, 0.37));
    model.camera_local_tone = Some(false);
    let scope = Scope { epoch: 1, salt: egui::Id::unique(("profile-scope", PHOTO)) };
    let mut h = harness(
        vec2(460., 300.),
        ProfileState { model, scope, pass: Pass::Real, actions: Vec::new(), rects: Vec::new(), hits: Vec::new() },
        |ui, s| {
            let pass = s.pass;
            let mut actions = Vec::new();
            run_pass(ui, pass, false, |ui| {
                let (placed, out) =
                    header::profile(ui, &s.model, s.scope, &Labels::default(), lightcraft_workspace_ui::text_field::Options::default());
                if let (Some(placed), Some(scalar)) = (&placed, s.model.profile_amount.as_ref())
                    && pass == Pass::Real
                {
                    basic::paint(ui, placed, scalar, scalar.parameter, &scalar.shown, &Labels::default());
                }
                actions.extend(out);
            });
            s.actions.extend(actions);
        },
    );
    h.run_steps(3);
    assert!(has(h.state(), "slider:profile.amount"));
    assert!(has(h.state(), "check:profile.cameraLocalTone"));
    h.get_by_role_and_label(Role::Slider, "Amount");
    h.get_by_role_and_label(Role::CheckBox, "Camera local tone mapping");

    click(&mut h, "check:profile.cameraLocalTone");
    assert_eq!(h.state_mut().actions, [HeaderAction::CameraLocalTone { photo: PHOTO, on: true }]);
    h.state_mut().actions.clear();

    // A held checkbox press from this photo cannot toggle the next photo's checkbox.
    let at = rect(h.state(), "check:profile.cameraLocalTone").center();
    button(&mut h, at, true);
    h.state_mut().model.photo = OTHER;
    h.state_mut().model.camera_local_tone = Some(false);
    h.run_steps(2);
    button(&mut h, at, false);
    h.run_steps(1);
    assert!(h.state().actions.is_empty(), "a held press from {PHOTO:?} activated {OTHER:?}");

    // The Profile Amount row follows the photo's scope salt.
    h.state_mut().model.photo = PHOTO;
    h.state_mut().scope = Scope { epoch: 1, salt: egui::Id::unique(("profile-scope", PHOTO)) };
    let first_slider = h.state().hits.iter().find(|(id, _)| id == "slider:profile.amount").unwrap().1.id;
    h.state_mut().model.photo = OTHER;
    h.state_mut().scope = Scope { epoch: 1, salt: egui::Id::unique(("profile-scope", OTHER)) };
    h.run_steps(2);
    let second_slider = h.state().hits.iter().find(|(id, _)| id == "slider:profile.amount").unwrap().1.id;
    assert_ne!(first_slider, second_slider);

    for pass in [Pass::Sizing, Pass::Measure] {
        h.state_mut().pass = pass;
        h.run_steps(2);
        assert!(h.state().rects.is_empty() && h.state().hits.is_empty(), "{pass:?} published profile controls");
        click_at(&mut h, at);
        assert!(h.state_mut().actions.is_empty(), "{pass:?} emitted Camera Local Tone");
    }
    h.state_mut().pass = Pass::Real;
    h.run_steps(2);
    assert!(has(h.state(), "check:profile.cameraLocalTone"));
}

#[test]
fn white_balance_mode_menu_picker_and_raw_relative_rows_emit_bound_requests() {
    struct WbState {
        model: WhiteBalance,
        scope: Scope,
        pass: Pass,
        actions: Vec<WhiteBalanceAction>,
        rects: Vec<(String, Rect)>,
        hits: Vec<(String, WidgetHit)>,
    }
    impl Recorded for WbState {
        fn record(&mut self, rects: Vec<(String, Rect)>, hits: Vec<(String, WidgetHit)>) {
            self.rects = rects;
            self.hits = hits;
        }
        fn rects(&self) -> &[(String, Rect)] {
            &self.rects
        }
    }
    let raw = WhiteBalance {
        photo: PHOTO,
        raw: true,
        scale: TemperatureScale::Logarithmic,
        mode: WbMode::Custom,
        picker: false,
        scalars: vec![
            scalar("wb.temp", "Temp", 8000.0, 6500.0, (2000.0, 50000.0), 50.0, 0.72),
            scalar("wb.tint", "Tint", 12.0, 0.0, (-150.0, 150.0), 1.0, 0.54),
        ],
    };
    let scope = Scope { epoch: 1, salt: egui::Id::unique(("wb-scope", PHOTO)) };
    let mut h = harness(
        vec2(460., 320.),
        WbState { model: raw, scope, pass: Pass::Real, actions: Vec::new(), rects: Vec::new(), hits: Vec::new() },
        |ui, s| {
            let pass = s.pass;
            let mut actions = Vec::new();
            run_pass(ui, pass, false, |ui| {
                let labels = Labels::default();
                let shown = white_balance::show(ui, &s.model, s.scope, &labels, lightcraft_workspace_ui::text_field::Options::default());
                if pass == Pass::Real {
                    for placed in &shown.rows {
                        if let Some(s) = s.model.scalars.get(placed.index) {
                            basic::paint(ui, placed, s, s.parameter, &s.shown, &labels);
                        }
                    }
                }
                actions.extend(shown.actions);
            });
            s.actions.extend(actions);
        },
    );
    h.run_steps(3);
    assert!(has(h.state(), "dropdown:wbMode"));
    assert!(has(h.state(), "icon:wbPicker"));
    assert!(has(h.state(), "slider:wb.temp") && has(h.state(), "slider:wb.tint"));
    assert!(!has(h.state(), "slider:wb.tempRel") && !has(h.state(), "slider:wb.tintRel"));
    h.get_by_role_and_label(Role::ComboBox, "Custom");
    let temp = h.get_by_role_and_label(Role::Slider, "Temp");
    assert_eq!(temp.accesskit_node().numeric_value(), Some(8000.0));
    assert_eq!(h.get_by_role_and_label(Role::Slider, "Tint").accesskit_node().numeric_value(), Some(12.0));
    assert!(painted(&h).iter().any(|t| t == "8000"));

    click(&mut h, "dropdown:wbMode");
    h.run_steps(3);
    for mode in WbMode::SELECTABLE {
        assert!(has(h.state(), &format!("wbMode:{}", mode.key())), "mode {}", mode.key());
    }
    assert!(!has(h.state(), "wbMode:custom"), "Custom is displayed but not selectable");
    click(&mut h, "wbMode:cloudy");
    assert_eq!(h.state_mut().actions, [WhiteBalanceAction::SetMode { photo: PHOTO, mode: WbMode::Cloudy }]);
    h.state_mut().actions.clear();

    click(&mut h, "icon:wbPicker");
    assert_eq!(h.state_mut().actions, [WhiteBalanceAction::TogglePicker { photo: PHOTO, active: false }]);
    h.state_mut().actions.clear();
    h.state_mut().model.picker = true;
    h.run_steps(2);
    click(&mut h, "icon:wbPicker");
    assert_eq!(h.state_mut().actions, [WhiteBalanceAction::TogglePicker { photo: PHOTO, active: true }]);
    h.state_mut().actions.clear();

    // A press begun on one photo cannot activate the picker or dropdown of the next.
    for id in ["icon:wbPicker", "dropdown:wbMode"] {
        h.state_mut().model.picker = false;
        h.state_mut().model.photo = PHOTO;
        h.state_mut().scope = Scope { epoch: 1, salt: egui::Id::unique(("wb-scope", PHOTO)) };
        h.run_steps(2);
        let at = rect(h.state(), id).center();
        button(&mut h, at, true);
        h.state_mut().model.photo = OTHER;
        h.state_mut().scope = Scope { epoch: 1, salt: egui::Id::unique(("wb-scope", OTHER)) };
        h.run_steps(2);
        button(&mut h, at, false);
        h.run_steps(1);
        assert!(h.state_mut().actions.is_empty(), "{id}: a held press crossed photos");
    }

    // Rendered files use the relative pair; the raw pair disappears.
    h.state_mut().model = WhiteBalance {
        photo: PHOTO,
        raw: false,
        scale: TemperatureScale::Mired,
        mode: WbMode::AsShot,
        picker: false,
        scalars: vec![
            scalar("wb.tempRel", "Temp", 0.0, 0.0, (-100.0, 100.0), 1.0, 0.5),
            scalar("wb.tintRel", "Tint", 0.0, 0.0, (-100.0, 100.0), 1.0, 0.5),
        ],
    };
    h.run_steps(3);
    assert!(has(h.state(), "slider:wb.tempRel") && has(h.state(), "slider:wb.tintRel"));
    assert!(!has(h.state(), "slider:wb.temp") && !has(h.state(), "slider:wb.tint"));
    h.get_by_role_and_label(Role::Slider, "Temp");

    for pass in [Pass::Sizing, Pass::Measure] {
        h.state_mut().pass = pass;
        h.run_steps(2);
        assert!(h.state().rects.is_empty() && h.state().hits.is_empty(), "{pass:?} published White Balance targets");
        let at = Pos2::new(200.0, 40.0);
        button(&mut h, at, true);
        button(&mut h, at, false);
        assert!(h.state_mut().actions.is_empty());
    }
    h.state_mut().pass = Pass::Real;
    h.run_steps(3);
    assert!(has(h.state(), "slider:wb.tempRel"));
}

#[test]
fn light_hdr_drawer_and_sdr_rows_keep_ids_actions_and_measurement_safety() {
    struct LightState {
        model: Light,
        pass: Pass,
        actions: Vec<LightAction>,
        rects: Vec<(String, Rect)>,
        hits: Vec<(String, WidgetHit)>,
    }
    impl Recorded for LightState {
        fn record(&mut self, rects: Vec<(String, Rect)>, hits: Vec<(String, WidgetHit)>) {
            self.rects = rects;
            self.hits = hits;
        }
        fn rects(&self) -> &[(String, Rect)] {
            &self.rects
        }
    }
    fn rows(sdr_open: bool) -> Vec<Scalar> {
        let mut rows = vec![
            scalar("hdr.maxEv", "HDR Headroom", 2.0, 3.0, (0.0, 5.0), 0.1, 0.4),
            scalar("light.exposure", "Exposure", 0.25, 0.0, (-4.0, 4.0), 0.05, 0.53),
            scalar("light.contrast", "Contrast", -10.0, 0.0, (-100.0, 100.0), 1.0, 0.45),
            scalar("light.highlights", "Highlights", 20.0, 0.0, (-100.0, 100.0), 1.0, 0.6),
            scalar("light.shadows", "Shadows", 15.0, 0.0, (-100.0, 100.0), 1.0, 0.575),
            scalar("light.whites", "Whites", -5.0, 0.0, (-100.0, 100.0), 1.0, 0.475),
            scalar("light.blacks", "Blacks", 5.0, 0.0, (-100.0, 100.0), 1.0, 0.525),
        ];
        if sdr_open {
            rows.extend([
                scalar("hdr.sdrBrightness", "SDR Brightness", 10.0, 0.0, (-100.0, 100.0), 1.0, 0.55),
                scalar("hdr.sdrContrast", "SDR Contrast", -20.0, 0.0, (-100.0, 100.0), 1.0, 0.4),
                scalar("hdr.sdrHighlights", "SDR Highlights", 5.0, 0.0, (-100.0, 100.0), 1.0, 0.525),
                scalar("hdr.sdrShadows", "SDR Shadows", -5.0, 0.0, (-100.0, 100.0), 1.0, 0.475),
                scalar("hdr.sdrWhites", "SDR Whites", 0.0, 0.0, (-100.0, 100.0), 1.0, 0.5),
                scalar("hdr.sdrClarity", "SDR Clarity", 15.0, 0.0, (-100.0, 100.0), 1.0, 0.575),
            ]);
        }
        rows
    }
    let model = Light { photo: PHOTO, hdr: true, hdr_visualize: false, sdr_open: false, rows: rows(false) };
    let mut h =
        harness(vec2(460., 1000.), LightState { model, pass: Pass::Real, actions: Vec::new(), rects: Vec::new(), hits: Vec::new() }, |ui, s| {
            let pass = s.pass;
            let mut actions = Vec::new();
            run_pass(ui, pass, false, |ui| {
                let labels = Labels::default();
                let shown = light::show(
                    ui,
                    &s.model,
                    Scope { epoch: 1, salt: egui::Id::unique("light-test") },
                    &labels,
                    lightcraft_workspace_ui::text_field::Options::default(),
                );
                if pass == Pass::Real {
                    for placed in &shown.rows {
                        if let Some(row) = s.model.rows.get(placed.index) {
                            basic::paint(ui, placed, row, row.parameter, &row.shown, &labels);
                        }
                    }
                }
                actions.extend(shown.actions);
            });
            s.actions.extend(actions);
        });
    h.run_steps(40);
    assert!(has(h.state(), "check:hdrVisualize"));
    assert!(has(h.state(), "slider:hdr.maxEv"));
    for id in ["light.exposure", "light.contrast", "light.highlights", "light.shadows", "light.whites", "light.blacks"] {
        assert!(has(h.state(), &format!("slider:{id}")), "{id}");
    }
    assert!(has(h.state(), "flyout:sdrRendition"));
    assert!(!has(h.state(), "slider:hdr.sdrBrightness"), "SDR rows stay closed");
    h.get_by_role_and_label(Role::CheckBox, "Visualize HDR");
    h.get_by_role_and_label(Role::Slider, "HDR Headroom");
    h.get_by_role_and_label(Role::DisclosureTriangle, "SDR Rendition");

    click(&mut h, "check:hdrVisualize");
    assert_eq!(h.state_mut().actions, [LightAction::SetHdrVisualize { photo: PHOTO, on: true }]);
    h.state_mut().actions.clear();
    click(&mut h, "flyout:sdrRendition");
    assert_eq!(h.state_mut().actions, [LightAction::ToggleSdr { photo: PHOTO }]);
    h.state_mut().actions.clear();

    // Open SDR Rendition reveals all six rows; HDR off closes the whole drawer.
    h.state_mut().model = Light { photo: PHOTO, hdr: true, hdr_visualize: true, sdr_open: true, rows: rows(true) };
    h.run_steps(3);
    for id in ["hdr.sdrBrightness", "hdr.sdrContrast", "hdr.sdrHighlights", "hdr.sdrShadows", "hdr.sdrWhites", "hdr.sdrClarity"] {
        assert!(has(h.state(), &format!("slider:{id}")), "{id}");
    }
    assert_eq!(SDR_FIRST_ROW, 7);
    h.get_by_role_and_label(Role::Slider, "SDR Clarity");

    h.state_mut().model = Light { photo: PHOTO, hdr: false, hdr_visualize: false, sdr_open: true, rows: rows(false) };
    h.run_steps(40);
    assert!(!has(h.state(), "check:hdrVisualize"));
    assert!(!has(h.state(), "slider:hdr.maxEv"));
    assert!(!has(h.state(), "flyout:sdrRendition"));
    assert!(has(h.state(), "slider:light.exposure"));

    for pass in [Pass::Sizing, Pass::Measure] {
        h.state_mut().model = Light { photo: PHOTO, hdr: true, hdr_visualize: false, sdr_open: true, rows: rows(true) };
        h.state_mut().pass = pass;
        h.run_steps(3);
        assert!(h.state().rects.is_empty() && h.state().hits.is_empty(), "{pass:?} published Light targets");
        let at = Pos2::new(200.0, 60.0);
        button(&mut h, at, true);
        button(&mut h, at, false);
        assert!(h.state_mut().actions.is_empty(), "{pass:?} emitted Light state changes");
    }
    h.state_mut().pass = Pass::Real;
    h.run_steps(40);
    assert!(has(h.state(), "check:hdrVisualize"));
}

#[test]
fn exposure_zones_component_supports_global_and_mask_scopes_with_warning_and_reset() {
    struct ZonesState {
        model: Zones,
        workspace: bool,
        pass: Pass,
        actions: Vec<ZoneAction>,
        rects: Vec<(String, Rect)>,
        hits: Vec<(String, WidgetHit)>,
    }
    impl Recorded for ZonesState {
        fn record(&mut self, rects: Vec<(String, Rect)>, hits: Vec<(String, WidgetHit)>) {
            self.rects = rects;
            self.hits = hits;
        }
        fn rects(&self) -> &[(String, Rect)] {
            &self.rects
        }
    }
    let fields = ["zone_whites", "zone_highlights", "zone_midtones", "zone_shadows", "zone_blacks"];
    let labels = ["Whites EV", "Highlights EV", "Midtones EV", "Shadows EV", "Blacks EV"];
    let global_rows = vec![
        scalar("light.zoneWhites", "Whites EV", 0.0, 0.0, (-2.0, 2.0), 0.01, 0.5),
        scalar("light.zoneHighlights", "Highlights EV", 0.0, 0.0, (-2.0, 2.0), 0.01, 0.5),
        scalar("light.zoneMidtones", "Midtones EV", 0.0, 0.0, (-2.0, 2.0), 0.01, 0.5),
        scalar("light.zoneShadows", "Shadows EV", 0.0, 0.0, (-2.0, 2.0), 0.01, 0.5),
        scalar("light.zoneBlacks", "Blacks EV", 2.0, 0.0, (-2.0, 2.0), 0.01, 1.0),
    ];
    let mut h = harness(
        vec2(460., 680.),
        ZonesState {
            model: Zones { photo: PHOTO, mask: None, open: true, warning: true, rows: global_rows },
            workspace: true,
            pass: Pass::Real,
            actions: Vec::new(),
            rects: Vec::new(),
            hits: Vec::new(),
        },
        |ui, s| {
            let pass = s.pass;
            let mut actions = Vec::new();
            run_pass(ui, pass, false, |ui| {
                let labels = Labels::default();
                let shown = zones::show(
                    ui,
                    &s.model,
                    Scope { epoch: 1, salt: egui::Id::unique("zones-test") },
                    s.workspace,
                    &labels,
                    lightcraft_workspace_ui::text_field::Options::default(),
                );
                if pass == Pass::Real {
                    for placed in &shown.rows {
                        if let Some(row) = s.model.rows.get(placed.index) {
                            basic::paint(ui, placed, row, row.parameter, &row.shown, &labels);
                        }
                    }
                }
                actions.extend(shown.actions);
            });
            s.actions.extend(actions);
        },
    );
    h.run_steps(3);
    assert!(has(h.state(), "flyout:lightZones"));
    assert!(has(h.state(), "button:resetLightZones"));
    assert!(!has(h.state(), "button:resetMaskZones"));
    for id in ["light.zoneWhites", "light.zoneHighlights", "light.zoneMidtones", "light.zoneShadows", "light.zoneBlacks"] {
        assert!(has(h.state(), &format!("slider:{id}")), "{id}");
    }
    h.get_by_role_and_label(Role::DisclosureTriangle, "Exposure Zones");
    h.get_by_label("Strong adjustments may be limited to preserve tonal order.");
    h.get_by_role_and_label(Role::Slider, "Blacks EV");

    click(&mut h, "flyout:lightZones");
    assert_eq!(h.state_mut().actions, [ZoneAction::Toggle { photo: PHOTO, mask: None }]);
    h.state_mut().actions.clear();
    click(&mut h, "button:resetLightZones");
    assert_eq!(h.state_mut().actions, [ZoneAction::Reset { photo: PHOTO, mask: None }]);
    h.state_mut().actions.clear();

    // The generic component renders a mask's zones with field-suffixed ids and its own reset.
    let mask_rows = fields
        .iter()
        .zip(labels)
        .map(|(field, label)| Scalar { id: Some((*field).to_owned()), ..scalar("light.zoneBlacks", label, 0.0, 0.0, (-2.0, 2.0), 0.01, 0.5) })
        .collect();
    h.state_mut().model = Zones { photo: PHOTO, mask: Some(7), open: true, warning: false, rows: mask_rows };
    h.state_mut().workspace = false;
    h.run_steps(3);
    assert!(has(h.state(), "flyout:maskZones") && has(h.state(), "button:resetMaskZones"));
    assert!(!has(h.state(), "flyout:lightZones") && !has(h.state(), "button:resetLightZones"));
    for field in fields {
        assert!(has(h.state(), &format!("slider:{field}")), "{field}");
    }
    assert!(h.query_by_label("Strong adjustments may be limited to preserve tonal order.").is_none(), "warning is hidden when clear");
    click(&mut h, "button:resetMaskZones");
    assert_eq!(h.state_mut().actions, [ZoneAction::Reset { photo: PHOTO, mask: Some(7) }]);
    h.state_mut().actions.clear();
    click(&mut h, "flyout:maskZones");
    assert_eq!(h.state_mut().actions, [ZoneAction::Toggle { photo: PHOTO, mask: Some(7) }]);
    h.state_mut().actions.clear();

    // Cross-photo held press cannot reset the next photo's zones.
    let at = rect(h.state(), "button:resetMaskZones").center();
    button(&mut h, at, true);
    h.state_mut().model.photo = OTHER;
    h.run_steps(2);
    button(&mut h, at, false);
    h.run_steps(1);
    assert!(h.state().actions.is_empty());

    for pass in [Pass::Sizing, Pass::Measure] {
        h.state_mut().pass = pass;
        h.run_steps(2);
        assert!(h.state().rects.is_empty() && h.state().hits.is_empty(), "{pass:?} published Zones targets");
        click_at(&mut h, at);
        assert!(h.state_mut().actions.is_empty(), "{pass:?} emitted a Zones action");
    }
}

#[test]
fn channel_mixer_renders_short_labels_spoken_names_and_bound_actions() {
    struct MixerState {
        model: ChannelMixer,
        pass: Pass,
        actions: Vec<ChannelMixerAction>,
        rects: Vec<(String, Rect)>,
        hits: Vec<(String, WidgetHit)>,
    }
    impl Recorded for MixerState {
        fn record(&mut self, rects: Vec<(String, Rect)>, hits: Vec<(String, WidgetHit)>) {
            self.rects = rects;
            self.hits = hits;
        }
        fn rects(&self) -> &[(String, Rect)] {
            &self.rects
        }
    }
    fn mixer() -> ChannelMixer {
        let ids = [
            ["channelMixer.red.red", "channelMixer.red.green", "channelMixer.red.blue"],
            ["channelMixer.green.red", "channelMixer.green.green", "channelMixer.green.blue"],
            ["channelMixer.blue.red", "channelMixer.blue.green", "channelMixer.blue.blue"],
        ];
        let spoken = [
            ["Red from Red", "Red from Green", "Red from Blue"],
            ["Green from Red", "Green from Green", "Green from Blue"],
            ["Blue from Red", "Blue from Green", "Blue from Blue"],
        ];
        let mut scalars = Vec::new();
        for (o, output) in Output::ALL.into_iter().enumerate() {
            for (i, input) in Output::ALL.into_iter().enumerate() {
                let value = if o == i { 100.0 } else { 0.0 };
                let field = format!("channelMixer.{}.{}", output.key(), input.key());
                let id = ids[o][i];
                assert_eq!(field, id);
                let mut row = scalar(id, input.name(), value, value, (-200.0, 200.0), 1.0, 0.75);
                row.spoken = Some(spoken[o][i]);
                scalars.push(row);
            }
        }
        ChannelMixer { photo: PHOTO, picker: false, scalars }
    }
    let mut h = harness(
        vec2(460., 820.),
        MixerState { model: mixer(), pass: Pass::Real, actions: Vec::new(), rects: Vec::new(), hits: Vec::new() },
        |ui, s| {
            let pass = s.pass;
            let mut actions = Vec::new();
            run_pass(ui, pass, false, |ui| {
                let labels = Labels::default();
                let shown = channel_mixer::show(
                    ui,
                    &s.model,
                    Scope { epoch: 1, salt: egui::Id::unique("channel-mixer-test") },
                    &labels,
                    lightcraft_workspace_ui::text_field::Options::default(),
                );
                if pass == Pass::Real {
                    for placed in &shown.rows {
                        if let Some(row) = s.model.scalars.get(placed.index) {
                            basic::paint(ui, placed, row, row.parameter, &row.shown, &labels);
                        }
                    }
                }
                actions.extend(shown.actions);
            });
            s.actions.extend(actions);
        },
    );
    h.run_steps(3);
    assert!(has(h.state(), "icon:mixerPicker") && has(h.state(), "button:mixerSwapRB"));
    for output in Output::ALL {
        for input in Output::ALL {
            assert!(has(h.state(), &format!("slider:channelMixer.{}.{}", output.key(), input.key())));
        }
    }
    let texts = painted(&h);
    for heading in ["Red Output", "Green Output", "Blue Output"] {
        assert!(texts.iter().any(|t| t == heading), "missing painted heading {heading}: {texts:?}");
    }
    assert!(texts.iter().any(|t| t == "Green"), "short caption painted: {texts:?}");
    for spoken in [
        "Red from Red",
        "Red from Green",
        "Red from Blue",
        "Green from Red",
        "Green from Green",
        "Green from Blue",
        "Blue from Red",
        "Blue from Green",
        "Blue from Blue",
    ] {
        h.get_by_role_and_label(Role::Slider, spoken);
    }
    assert_eq!(h.get_by_role_and_label(Role::Slider, "Red from Green").accesskit_node().numeric_value(), Some(0.0));

    click(&mut h, "icon:mixerPicker");
    assert_eq!(h.state_mut().actions, [ChannelMixerAction::TogglePicker { photo: PHOTO, active: false }]);
    h.state_mut().actions.clear();
    click(&mut h, "button:mixerSwapRB");
    assert_eq!(h.state_mut().actions, [ChannelMixerAction::SwapRedBlue { photo: PHOTO }]);
    h.state_mut().actions.clear();
    h.state_mut().model.picker = true;
    h.run_steps(2);
    click(&mut h, "icon:mixerPicker");
    assert_eq!(h.state_mut().actions, [ChannelMixerAction::TogglePicker { photo: PHOTO, active: true }]);
    h.state_mut().actions.clear();

    for id in ["icon:mixerPicker", "button:mixerSwapRB"] {
        h.state_mut().model.picker = false;
        h.state_mut().model.photo = PHOTO;
        h.run_steps(2);
        let at = rect(h.state(), id).center();
        button(&mut h, at, true);
        h.state_mut().model.photo = OTHER;
        h.run_steps(2);
        button(&mut h, at, false);
        h.run_steps(1);
        assert!(h.state_mut().actions.is_empty(), "{id}: a held press crossed photos");
    }

    for pass in [Pass::Sizing, Pass::Measure] {
        h.state_mut().pass = pass;
        h.run_steps(2);
        assert!(h.state().rects.is_empty() && h.state().hits.is_empty(), "{pass:?} published Channel Mixer targets");
        let at = Pos2::new(100.0, 40.0);
        button(&mut h, at, true);
        button(&mut h, at, false);
        assert!(h.state_mut().actions.is_empty(), "{pass:?} emitted a Channel Mixer action");
    }
    h.state_mut().pass = Pass::Real;
    h.run_steps(3);
    assert!(has(h.state(), "button:mixerSwapRB"));
}

#[test]
fn top_color_and_editor_rows_keep_rows_and_dock_actions() {
    struct EditorState {
        color: Color,
        row: Row,
        actions: Vec<EditorAction>,
        rects: Vec<(String, Rect)>,
        hits: Vec<(String, WidgetHit)>,
    }
    impl Recorded for EditorState {
        fn record(&mut self, rects: Vec<(String, Rect)>, hits: Vec<(String, WidgetHit)>) {
            self.rects = rects;
            self.hits = hits;
        }
        fn rects(&self) -> &[(String, Rect)] {
            &self.rects
        }
    }
    let color = Color {
        photo: PHOTO,
        scalars: vec![
            scalar("color.vibrance", "Vibrance", 25.0, 0.0, (-100.0, 100.0), 1.0, 0.625),
            scalar("color.saturation", "Saturation", -10.0, 0.0, (-100.0, 100.0), 1.0, 0.45),
        ],
    };
    let row = Row { photo: PHOTO, editor: Editor::Curve, bw: false, open: true, side: false, dockable: true };
    let mut h = harness(vec2(460., 400.), EditorState { color, row, actions: Vec::new(), rects: Vec::new(), hits: Vec::new() }, |ui, s| {
        let labels = Labels::default();
        let shown = color::show(
            ui,
            &s.color,
            Scope { epoch: 1, salt: egui::Id::unique("color-test") },
            &labels,
            lightcraft_workspace_ui::text_field::Options::default(),
        );
        for placed in &shown.rows {
            if let Some(row) = s.color.scalars.get(placed.index) {
                basic::paint(ui, placed, row, row.parameter, &row.shown, &labels);
            }
        }
        if let Some(action) = editor::show(ui, &s.row, &labels, true) {
            s.actions.push(action);
        }
    });
    h.run_steps(3);
    assert!(has(h.state(), "slider:color.vibrance") && has(h.state(), "slider:color.saturation"));
    assert!(has(h.state(), "flyout:curve") && has(h.state(), "icon:dock-curve"));
    h.get_by_role_and_label(Role::Slider, "Vibrance");
    h.get_by_role_and_label(Role::DisclosureTriangle, "Curve");
    h.get_by_role_and_label(Role::Button, "Open in side panel");

    click(&mut h, "icon:dock-curve");
    assert_eq!(h.state_mut().actions, [EditorAction::ToggleDock { photo: PHOTO, editor: Editor::Curve }]);
    h.state_mut().actions.clear();
    click(&mut h, "flyout:curve");
    assert_eq!(h.state_mut().actions, [EditorAction::Toggle { photo: PHOTO, editor: Editor::Curve }]);
    h.state_mut().actions.clear();

    // B&W photos rename the mixer row; a non-dockable row has no dock button.
    h.state_mut().row = Row { photo: PHOTO, editor: Editor::Mixer, bw: true, open: false, side: false, dockable: false };
    h.run_steps(3);
    assert!(has(h.state(), "flyout:mixer"));
    assert!(!has(h.state(), "icon:dock-mixer"));
    h.get_by_role_and_label(Role::DisclosureTriangle, "B&W Mixer");
    click(&mut h, "flyout:mixer");
    assert_eq!(h.state_mut().actions, [EditorAction::Toggle { photo: PHOTO, editor: Editor::Mixer }]);
    h.state_mut().actions.clear();

    h.state_mut().row = Row { photo: PHOTO, editor: Editor::Grading, bw: false, open: false, side: false, dockable: true };
    h.run_steps(3);
    assert!(has(h.state(), "flyout:grading") && has(h.state(), "icon:dock-grading"));
    h.get_by_role_and_label(Role::DisclosureTriangle, "Color Grading");
    click(&mut h, "flyout:grading");
    assert_eq!(h.state_mut().actions, [EditorAction::Toggle { photo: PHOTO, editor: Editor::Grading }]);
}
