//! The migrated mask view edits the real session, with one undo lease per drag.
use super::*;
use egui::{Event, Modifiers, PointerButton, Vec2};
struct Frames {
    ctx: egui::Context,
    app: LightcraftApp,
    time: f64,
    rects: Vec<(String, Rect)>,
}
impl Frames {
    fn new() -> Self {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        crate::theme::apply(&ctx);
        let mut app = LightcraftApp::new(lightcraft_engine::Session::with_demo(), crate::Services { png: None, ..Default::default() });
        app.install_framework(&ctx);
        app.run("mask.add", json!({"kind":"radial"})).unwrap();
        let mid = app.session.active_mask.unwrap();
        app.run("mask.adjust", json!({"id":mid,"values":{"curves":{"luma":[[0.,0.],[0.5,0.5],[1.,1.]],"red":[[0.,0.],[0.5,0.7],[1.,1.]]}}})).unwrap();
        let mut f = Self { ctx, app, time: 0., rects: vec![] };
        f.settle();
        f
    }
    fn frame(&mut self, events: Vec<Event>) {
        let _ = crate::widgets::take_registries(&self.ctx);
        self.time += 0.05;
        let raw = crate::headless::HeadlessView::raw_input(Vec2::new(400., 1000.), 1., self.time, events);
        let id = self.app.session.active().unwrap();
        let d = self.app.session.develop_of(id).unwrap();
        let m = d.masks.iter().find(|m| Some(m.id) == self.app.session.active_mask).unwrap();
        let mut out = self.ctx.run_ui(raw, |ui| mask_curve(&mut self.app, ui, m.id));
        out.textures_delta.clear();
        self.rects = crate::widgets::take_registries(&self.ctx).0;
    }
    fn settle(&mut self) {
        for _ in 0..3 {
            self.frame(vec![]);
        }
    }
    fn at(&self, id: &str) -> Pos2 {
        self.rects.iter().find(|(key, _)| key == id).unwrap_or_else(|| panic!("missing {id}: {:?}", self.rects)).1.center()
    }
    fn press(&mut self, at: Pos2, down: bool) {
        self.frame(vec![
            Event::PointerMoved(at),
            Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: down, modifiers: Modifiers::NONE },
        ]);
    }
    fn click(&mut self, id: &str) {
        let at = self.at(id);
        self.press(at, true);
        self.press(at, false);
        self.settle();
    }
    fn settings(&self) -> std::sync::Arc<DevelopSettings> {
        self.app.session.develop_of(self.app.session.active().unwrap()).unwrap()
    }
}
#[test]
fn mask_graph_release_outside_commits_once_and_escape_restores_full_settings() {
    for cancel in [false, true] {
        let mut f = Frames::new();
        let before = f.settings();
        let undo = f.app.session.undo.len();
        let at = f.at("maskCurve");
        f.press(at, true);
        f.frame(vec![Event::PointerMoved(at + egui::vec2(20., -30.))]);
        f.frame(vec![Event::PointerMoved(at + egui::vec2(40., -50.))]);
        assert_ne!(f.settings(), before);
        assert_eq!(f.app.session.undo.len(), undo);
        if cancel {
            f.frame(vec![Event::Key {
                key: egui::Key::Escape,
                physical_key: Some(egui::Key::Escape),
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }]);
        } else {
            f.press(egui::pos2(600., 1100.), false);
        }
        f.settle();
        assert!(f.app.session.interaction.is_none());
        assert!(f.app.caches.parameter_drag.is_none());
        if cancel {
            assert_eq!(f.settings(), before);
            assert_eq!(f.app.session.undo.len(), undo);
        } else {
            assert_eq!(f.app.session.undo.len(), undo + 1);
            f.app.run("edit.undo", json!({})).unwrap();
            assert_eq!(f.settings(), before);
        }
    }
}
#[test]
fn mask_numeric_point_edit_and_reset_only_change_the_selected_channel_and_undo() {
    let mut f = Frames::new();
    f.click("button:maskCurveChannel-red");
    f.click("button:maskPoint-next");
    let before = f.settings();
    let undo = f.app.session.undo.len();
    f.click("sliderValue:maskCurveOutput");
    f.frame(vec![Event::Text("180".into())]);
    f.frame(vec![Event::Key {
        key: egui::Key::Enter,
        physical_key: Some(egui::Key::Enter),
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }]);
    f.settle();
    let mid = f.app.session.active_mask.unwrap();
    let changed = f.settings();
    let a = before.masks.iter().find(|m| m.id == mid).unwrap().adjust.curves.as_ref().unwrap();
    let b = changed.masks.iter().find(|m| m.id == mid).unwrap().adjust.curves.as_ref().unwrap();
    assert_eq!(a.luma, b.luma);
    assert_eq!(before.curve, changed.curve);
    assert!((b.red[1][1] - 180. / 255.).abs() < 1e-12);
    assert_eq!(f.app.session.undo.len(), undo + 1);
    f.click("button:resetMaskChannel");
    let reset = f.settings();
    let curves = reset.masks.iter().find(|m| m.id == mid).unwrap().adjust.curves.as_ref().unwrap();
    assert!(curves.red.is_empty());
    assert_eq!(a.luma, curves.luma);
    f.app.run("edit.undo", json!({})).unwrap();
    assert_eq!(f.settings(), changed);
    f.app.run("edit.undo", json!({})).unwrap();
    assert_eq!(f.settings(), before);
}

#[test]
fn unsupported_saved_global_channels_keep_the_point_graph_without_claiming_a_selected_channel() {
    for channel in ["unknown-saved-channel", "luma"] {
        let mut f = Frames::new();
        f.ctx.enable_accesskit();
        f.app.ui.curve_channel = channel.into();
        let id = f.app.session.active().unwrap();
        let before = f.settings();
        let _ = crate::widgets::take_registries(&f.ctx);
        let mut out =
            f.ctx.run_ui(crate::headless::HeadlessView::raw_input(Vec2::new(400., 1000.), 1., 1., vec![]), |ui| curve_editor(&mut f.app, ui, id));
        out.textures_delta.clear();
        let (rects, _) = crate::widgets::take_registries(&f.ctx);
        assert!(rects.iter().any(|(key, _)| key == "curve"));
        let nodes = out.platform_output.accesskit_update.unwrap().nodes;
        let channels: Vec<_> = nodes.iter().filter(|(_, n)| n.label().is_some_and(|label| label.starts_with("Curve channel "))).collect();
        assert_eq!(channels.len(), 5);
        assert!(channels.iter().all(|(_, n)| n.toggled() != Some(egui::accesskit::Toggled::True)));
        assert_eq!(f.app.ui.curve_channel, channel);
        assert_eq!(f.settings(), before);
    }
}
