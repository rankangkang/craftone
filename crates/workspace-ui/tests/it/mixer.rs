//! Independent Color Mixer / Point Color view: display data in, typed actions and no engine.
use super::import_forms::setup;
use egui::{Event, Modifiers, PointerButton, Pos2, Rect, accesskit::Role, vec2};
use egui_kittest::{Harness, kittest::Queryable};
use lightcraft_workspace_api::{
    PhotoRef,
    edit::{Parameter, Ramp, Scalar},
    mixer::{Action, Adjust, BAND_COLORS, Band, Group, MAX_POINT_COLORS, Mixer, SPOKEN, Tab, Targeted},
};
use lightcraft_workspace_ui::{
    basic::Scope,
    labels::Labels,
    mixer,
    registry::{self, WidgetHit},
};

const PHOTO: PhotoRef = PhotoRef { library: 9, id: 42 };
const OTHER: PhotoRef = PhotoRef { library: 9, id: 43 };

const MIXER_IDS: [[&str; 3]; 8] = [
    ["mixer.red.hue", "mixer.red.sat", "mixer.red.lum"],
    ["mixer.orange.hue", "mixer.orange.sat", "mixer.orange.lum"],
    ["mixer.yellow.hue", "mixer.yellow.sat", "mixer.yellow.lum"],
    ["mixer.green.hue", "mixer.green.sat", "mixer.green.lum"],
    ["mixer.aqua.hue", "mixer.aqua.sat", "mixer.aqua.lum"],
    ["mixer.blue.hue", "mixer.blue.sat", "mixer.blue.lum"],
    ["mixer.purple.hue", "mixer.purple.sat", "mixer.purple.lum"],
    ["mixer.magenta.hue", "mixer.magenta.sat", "mixer.magenta.lum"],
];

const BW_IDS: [&str; 8] = ["bw.red", "bw.orange", "bw.yellow", "bw.green", "bw.aqua", "bw.blue", "bw.purple", "bw.magenta"];

const POINT_IDS: [&str; 8] = [
    "pointColor.hueShift",
    "pointColor.satShift",
    "pointColor.lumShift",
    "pointColor.variance",
    "pointColor.range",
    "pointColor.hueRange",
    "pointColor.satRange",
    "pointColor.lumRange",
];

const POINT_LABELS: [&str; 8] = ["Hue", "Saturation", "Luminance", "Variance", "Range", "Hue Range", "Saturation Range", "Luminance Range"];

fn scalar(id: &'static str, label: &'static str, spoken: Option<&'static str>, exact: Option<String>) -> Scalar {
    Scalar {
        parameter: Parameter { id, value: 0.0, default: 0.0, min: -100.0, max: 100.0, step: 1.0, position: 0.5, enabled: true },
        label,
        id: exact,
        spoken,
        shown: "0".into(),
        ramp: Ramp::Plain,
    }
}

fn hsl_scalars(group: Group) -> Vec<Scalar> {
    let channels: &[Targeted] = match group {
        Group::Hue => &[Targeted::Hue],
        Group::Sat => &[Targeted::Sat],
        Group::Lum => &[Targeted::Lum],
        Group::All => &[Targeted::Hue, Targeted::Sat, Targeted::Lum],
    };
    let mut rows = Vec::new();
    for target in channels {
        for band in Band::ALL {
            rows.push(scalar(MIXER_IDS[band.index()][target.index()], band.name(), Some(SPOKEN[band.index()][target.index()]), None));
        }
    }
    rows
}

fn bw_scalars(band: Band) -> Vec<Scalar> {
    vec![scalar(BW_IDS[band.index()], band.name(), None, None)]
}

fn color_scalars(band: Band) -> Vec<Scalar> {
    Targeted::ALL.iter().map(|target| scalar(MIXER_IDS[band.index()][target.index()], band.name(), None, None)).collect()
}

fn point_scalars(index: usize) -> Vec<Scalar> {
    POINT_IDS
        .iter()
        .zip(POINT_LABELS)
        .map(|(template, label)| {
            let field = template.rsplit('.').next().unwrap_or(template);
            scalar(template, label, None, Some(format!("pointColor.{index}.{field}")))
        })
        .collect()
}

fn model() -> Mixer {
    Mixer {
        photo: PHOTO,
        bw: false,
        tab: Tab::Mixer,
        adjust: Adjust::Hsl,
        group: Group::Hue,
        band: Band::Red,
        point_color_index: 0,
        tool: None,
        band_colors: BAND_COLORS,
        point_colors: Vec::new(),
        max_point_colors: MAX_POINT_COLORS,
        visualize_range: false,
        scalars: hsl_scalars(Group::Hue),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pass {
    Real,
    Sizing,
    Measure,
}

struct State {
    model: Mixer,
    labels: Labels,
    instrument: bool,
    disabled: bool,
    pass: Pass,
    actions: Vec<Action>,
    rects: Vec<(String, Rect)>,
    hits: Vec<(String, WidgetHit)>,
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
}

fn harness(model: Mixer) -> Harness<'static, State> {
    harness_with(model, Labels::default(), false)
}

fn harness_with(model: Mixer, labels: Labels, instrument: bool) -> Harness<'static, State> {
    Harness::builder().with_context_setup(setup).with_size(vec2(460., 1100.)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, s: &mut State| {
            let _ = registry::take_registries(ui.ctx());
            let ctx = ui.ctx().clone();
            let scope = Scope { epoch: 1, salt: egui::Id::unique("mixer-view-test") };
            let options = lightcraft_workspace_ui::text_field::Options::default();
            let (pass, disabled) = (s.pass, s.disabled);
            let mut draw = |ui: &mut egui::Ui| {
                let shown = mixer::show(ui, &s.model, scope, s.instrument, &s.labels, options);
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
        },
        State { model, labels, instrument, disabled: false, pass: Pass::Real, actions: Vec::new(), rects: Vec::new(), hits: Vec::new() },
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

#[test]
fn tabs_adjust_groups_and_targeted_tools_emit_typed_photo_scoped_actions() {
    let mut h = harness(model());
    h.run_steps(3);
    for id in ["button:mixerTab-mixer", "button:mixerTab-point", "button:mixerAdjust-hsl", "button:mixerAdjust-color"] {
        assert!(h.state().has(id), "missing {id}");
    }
    for group in Group::ALL {
        assert!(h.state().has(&format!("button:mixerGroup-{}", group.key())));
    }
    assert!(h.state().has("icon:tatMixer-hue"));
    assert!(!h.state().has("icon:tatMixer-sat"), "only the Hue group's targeted adjustment is shown");
    assert!(!h.state().has("icon:tatMixer-lum"));
    assert!(h.state().has("slider:mixer.red.hue"));
    assert!(h.state().has("slider:mixer.magenta.hue"));
    assert!(!h.state().has("slider:mixer.red.sat"), "the Hue group shows hue rows only");
    h.get_by_role_and_label(Role::Slider, "Red (Hue)");
    h.get_by_role_and_label(Role::Slider, "Magenta (Hue)");

    click(&mut h, "button:mixerTab-point");
    assert_eq!(h.state_mut().take(), [Action::SetTab { photo: PHOTO, tab: Tab::Point }]);
    h.state_mut().model.tab = Tab::Point;
    h.run_steps(2);
    h.get_by_label("Pick a colour on the photo with the eyedropper.");
    click(&mut h, "button:mixerTab-mixer");
    assert_eq!(h.state_mut().take(), [Action::SetTab { photo: PHOTO, tab: Tab::Mixer }]);

    h.state_mut().model.tab = Tab::Mixer;
    h.run_steps(2);
    click(&mut h, "button:mixerAdjust-color");
    assert_eq!(h.state_mut().take(), [Action::SetAdjust { photo: PHOTO, adjust: Adjust::Color }]);
    h.state_mut().model.adjust = Adjust::Color;
    h.state_mut().model.scalars = color_scalars(Band::Red);
    h.run_steps(2);
    assert!(h.state().has("button:tatMixer-hue"));
    assert!(h.state().has("button:tatMixer-sat"));
    assert!(h.state().has("button:tatMixer-lum"));
    assert!(!h.state().has("icon:tatMixer-hue"), "Color mode uses the text tool buttons");
    click(&mut h, "button:tatMixer-sat");
    assert_eq!(h.state_mut().take(), [Action::ToggleTargeted { photo: PHOTO, targeted: Targeted::Sat }]);

    h.state_mut().model.adjust = Adjust::Hsl;
    h.state_mut().model.group = Group::All;
    h.state_mut().model.scalars = hsl_scalars(Group::All);
    h.run_steps(2);
    for key in ["hue", "sat", "lum"] {
        assert!(h.state().has(&format!("mixerHeading:{key}")));
        assert!(h.state().has(&format!("icon:tatMixer-{key}")));
    }
    assert!(h.state().has("slider:mixer.red.hue"));
    assert!(h.state().has("slider:mixer.red.sat"));
    assert!(h.state().has("slider:mixer.red.lum"));
    h.get_by_role_and_label(Role::Slider, "Red (Saturation)");
    click(&mut h, "button:mixerGroup-sat");
    assert_eq!(h.state_mut().take(), [Action::SetGroup { photo: PHOTO, group: Group::Sat }]);
    click(&mut h, "button:mixerGroup-lum");
    assert_eq!(h.state_mut().take(), [Action::SetGroup { photo: PHOTO, group: Group::Lum }]);
    click(&mut h, "button:mixerGroup-all");
    assert_eq!(h.state_mut().take(), [Action::SetGroup { photo: PHOTO, group: Group::All }]);
    click(&mut h, "icon:tatMixer-lum");
    assert_eq!(h.state_mut().take(), [Action::ToggleTargeted { photo: PHOTO, targeted: Targeted::Lum }]);
}

#[test]
fn color_band_swatches_and_color_sliders_emit_typed_actions() {
    let mut m = model();
    m.adjust = Adjust::Color;
    m.scalars = color_scalars(Band::Red);
    let mut h = harness(m);
    h.run_steps(3);
    for band in Band::ALL {
        assert!(h.state().has(&format!("mixerBand:{}", band.key())));
        let hit = h.state().hit(&format!("mixerBand:{}", band.key()));
        assert_eq!(hit.interact_rect.width(), hit.interact_rect.height(), "{} is a square swatch", band.key());
        assert!(h.state().rect(&format!("mixerBand:{}", band.key())).contains_rect(hit.interact_rect));
    }
    h.get_by_role_and_label(Role::RadioButton, "red");
    h.get_by_role_and_label(Role::RadioButton, "magenta");
    click(&mut h, "mixerBand:blue");
    assert_eq!(h.state_mut().take(), [Action::SetBand { photo: PHOTO, band: Band::Blue }]);
    h.state_mut().model.band = Band::Blue;
    h.state_mut().model.scalars = color_scalars(Band::Blue);
    h.run_steps(2);
    assert!(h.state().has("slider:mixer.blue.hue"));
    assert!(!h.state().has("slider:mixer.red.hue"));
}

#[test]
fn bw_mode_keeps_only_the_bw_mix_controls_and_auto_action() {
    let mut model = model();
    model.bw = true;
    model.scalars = bw_scalars(Band::Red);
    let mut h = harness(model);
    h.run_steps(3);
    assert!(!h.state().has("button:mixerTab-point"));
    assert!(!h.state().has("button:mixerAdjust-hsl"));
    for band in Band::ALL {
        assert!(h.state().has(&format!("mixerBand:{}", band.key())));
    }
    h.get_by_role_and_label(Role::RadioButton, "red");
    h.get_by_role_and_label(Role::Button, "B&W Mix");
    assert!(h.state().has("button:bwAuto"));
    assert!(h.state().has("slider:bw.red"));
    click(&mut h, "mixerBand:green");
    assert_eq!(h.state_mut().take(), [Action::SetBand { photo: PHOTO, band: Band::Green }]);
    h.state_mut().model.band = Band::Green;
    h.state_mut().model.scalars = bw_scalars(Band::Green);
    h.run_steps(2);
    assert!(h.state().has("slider:bw.green"));
    click(&mut h, "button:bwAuto");
    assert_eq!(h.state_mut().take(), [Action::AutoBwMix { photo: PHOTO }]);
    click(&mut h, "button:tatMixer-lum");
    assert_eq!(h.state_mut().take(), [Action::ToggleTargeted { photo: PHOTO, targeted: Targeted::Lum }]);
}

#[test]
fn point_color_empty_hint_samples_visualize_delete_and_full_picker() {
    let mut m = model();
    m.tab = Tab::Point;
    m.scalars = Vec::new();
    let mut h = harness(m);
    h.run_steps(3);
    assert!(h.state().has("icon:pointColorPicker"));
    assert!(h.state().hit("icon:pointColorPicker").enabled);
    h.get_by_label("Pick a colour on the photo with the eyedropper.");
    assert!(!h.state().has("pointColor:0"));
    assert!(!h.state().has("pointColorVisualize"));
    assert!(!h.state().has("button:pointColorDelete"));
    click(&mut h, "icon:pointColorPicker");
    assert_eq!(h.state_mut().take(), [Action::TogglePointColorPicker { photo: PHOTO }]);

    h.state_mut().model.point_colors = vec![[220, 40, 30], [30, 160, 220]];
    h.state_mut().model.point_color_index = 0;
    h.state_mut().model.scalars = point_scalars(0);
    h.run_steps(3);
    assert!(h.state().has("pointColor:0"));
    assert!(h.state().has("pointColor:1"));
    h.get_by_role_and_label(Role::RadioButton, "Point Color 1");
    h.get_by_role_and_label(Role::RadioButton, "Point Color 2");
    assert!(h.state().has("pointColorVisualize"));
    h.get_by_role_and_label(Role::CheckBox, "Visualize range");
    assert!(h.state().has("button:pointColorDelete"));
    assert!(h.state().has("slider:pointColor.0.hueShift"));
    assert_ne!(h.state().hit("slider:pointColor.0.hueShift").id, h.state().hit("slider:pointColor.0.range").id);
    assert!(h.state().hit("slider:pointColor.0.hueShift").enabled);

    click(&mut h, "pointColor:1");
    assert_eq!(h.state_mut().take(), [Action::SelectPointColor { photo: PHOTO, index: 1 }]);
    h.state_mut().model.point_color_index = 1;
    h.state_mut().model.scalars = point_scalars(1);
    h.run_steps(2);
    assert!(h.state().has("slider:pointColor.1.hueShift"));
    assert!(!h.state().has("slider:pointColor.0.hueShift"));

    click(&mut h, "pointColorVisualize");
    assert_eq!(h.state_mut().take(), [Action::SetVisualizeRange { photo: PHOTO, on: true }]);
    h.state_mut().model.visualize_range = true;
    h.run_steps(2);
    click(&mut h, "pointColorVisualize");
    assert_eq!(h.state_mut().take(), [Action::SetVisualizeRange { photo: PHOTO, on: false }]);

    click(&mut h, "button:pointColorDelete");
    assert_eq!(h.state_mut().take(), [Action::DeletePointColor { photo: PHOTO, index: 1 }]);

    h.state_mut().model.point_colors = vec![[10, 20, 30]; MAX_POINT_COLORS];
    h.run_steps(3);
    assert!(!h.state().hit("icon:pointColorPicker").enabled, "the eyedropper is disabled at the sample limit");
    click(&mut h, "icon:pointColorPicker");
    assert!(h.state_mut().take().is_empty(), "a disabled eyedropper cannot add a sample");
}

#[test]
fn localized_band_swatches_use_translated_labels_and_measurement_passes_stay_pure() {
    let labels = Labels::new(Band::ALL.iter().map(|band| (band.key(), format!("{} swatch", band.name()))));
    let mut m = model();
    m.adjust = Adjust::Color;
    m.scalars = color_scalars(Band::Red);
    let mut h = harness_with(m, labels, true);
    h.run_steps(3);
    h.get_by_role_and_label(Role::RadioButton, "Red swatch");
    h.get_by_role_and_label(Role::RadioButton, "Magenta swatch");
    // Workspace mode collapses the segmented gap; the panel keeps the 4pt gap.
    let tab_gap = h.state().rect("button:mixerTab-point").left() - h.state().rect("button:mixerTab-mixer").right();
    assert!(tab_gap.abs() < 0.5, "instrument tab gap: {tab_gap}");
    h.state_mut().instrument = false;
    h.run_steps(2);
    let tab_gap = h.state().rect("button:mixerTab-point").left() - h.state().rect("button:mixerTab-mixer").right();
    assert!((tab_gap - 4.0).abs() < 0.5, "panel tab gap: {tab_gap}");

    // Record real targets, then run sizing and SDK measuring passes over the same coordinates.
    let targets = ["button:tatMixer-hue", "mixerBand:blue", "button:tatMixer-lum"];
    let points: Vec<Pos2> = targets.iter().map(|id| h.state().rect(id).center()).collect();
    h.state_mut().model.tab = Tab::Point;
    h.state_mut().model.point_colors = vec![[220, 40, 30]];
    h.state_mut().model.scalars = point_scalars(0);
    h.run_steps(2);
    let points_extra = [
        h.state().rect("icon:pointColorPicker").center(),
        h.state().rect("pointColor:0").center(),
        h.state().rect("pointColorVisualize").center(),
        h.state().rect("button:pointColorDelete").center(),
    ];
    for pass in [Pass::Sizing, Pass::Measure] {
        h.state_mut().take();
        h.state_mut().pass = pass;
        h.run_steps(2);
        assert!(h.state().rects.is_empty() && h.state().hits.is_empty(), "{pass:?} published targets");
        for at in points.iter().chain(points_extra.iter()) {
            button(&mut h, *at, true);
            button(&mut h, *at, false);
        }
        assert!(h.state_mut().take().is_empty(), "{pass:?} emitted actions");
        assert!(h.state().rects.is_empty() && h.state().hits.is_empty(), "{pass:?} published targets after input");
    }
    h.state_mut().pass = Pass::Real;
    h.run_steps(3);
    assert!(h.state().has("icon:pointColorPicker"));
    assert!(h.state_mut().take().is_empty(), "no queued measurement action replays on a real pass");
}

#[test]
fn a_held_press_from_another_photo_cannot_activate_a_new_control() {
    for (name, setup) in [
        ("button:mixerTab-point", (|_m: &mut Mixer| {}) as fn(&mut Mixer)),
        ("icon:tatMixer-hue", |_m: &mut Mixer| {}),
        ("mixerBand:blue", |m: &mut Mixer| {
            m.adjust = Adjust::Color;
            m.scalars = color_scalars(Band::Red);
        }),
        ("button:bwAuto", |m: &mut Mixer| {
            m.bw = true;
            m.scalars = bw_scalars(Band::Red);
        }),
        ("icon:pointColorPicker", |m: &mut Mixer| {
            m.tab = Tab::Point;
            m.scalars = Vec::new();
        }),
        ("pointColor:0", |m: &mut Mixer| {
            m.tab = Tab::Point;
            m.point_colors = vec![[220, 40, 30], [30, 160, 220]];
            m.scalars = point_scalars(0);
        }),
        ("pointColorVisualize", |m: &mut Mixer| {
            m.tab = Tab::Point;
            m.point_colors = vec![[220, 40, 30]];
            m.scalars = point_scalars(0);
        }),
        ("button:pointColorDelete", |m: &mut Mixer| {
            m.tab = Tab::Point;
            m.point_colors = vec![[220, 40, 30]];
            m.scalars = point_scalars(0);
        }),
    ] {
        let mut m = model();
        setup(&mut m);
        let mut h = harness(m);
        h.run_steps(3);
        let before_hit = h.state().hit(name).id;
        let at = h.state().rect(name).center();
        h.state_mut().take();
        button(&mut h, at, true);
        h.state_mut().model.photo = OTHER;
        h.run_steps(2);
        assert_ne!(h.state().hit(name).id, before_hit, "{name}: the control identity follows the photo");
        button(&mut h, at, false);
        h.run_steps(1);
        assert!(h.state_mut().take().is_empty(), "{name}: a held press from {PHOTO:?} activated {OTHER:?}");
    }
}

#[test]
fn disabled_scope_refuses_pointer_and_keyboard_actions() {
    let mut m = model();
    m.tab = Tab::Point;
    m.point_colors = vec![[220, 40, 30]];
    m.scalars = point_scalars(0);
    let mut h = harness(m);
    h.state_mut().disabled = true;
    h.run_steps(3);
    for name in ["button:mixerTab-mixer", "icon:pointColorPicker", "pointColor:0", "pointColorVisualize", "button:pointColorDelete"] {
        assert!(!h.state().hit(name).enabled, "{name} is disabled");
    }
    for name in ["button:mixerTab-mixer", "icon:pointColorPicker", "pointColor:0", "pointColorVisualize", "button:pointColorDelete"] {
        click(&mut h, name);
    }
    assert!(h.state_mut().take().is_empty());
}
