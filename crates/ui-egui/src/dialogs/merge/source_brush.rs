//! Local choices stay out of saved defaults. Commit a stroke on release so
//! dragging does not repeatedly decode the source photos.
use super::{BRACKET, MergeDialog, num};
use crate::i18n::{tr, tr_format};
use lightcraft_develop::ControlSpec;
use lightcraft_engine::merge::stacking::brush::{Action, Stroke};

pub(super) struct Brush {
    pub enabled: bool,
    source: usize,
    action: Action,
    radius: f64,
    x: f64,
    y: f64,
    points: Vec<[f32; 2]>,
}
impl Default for Brush {
    fn default() -> Self {
        Self { enabled: false, source: 1, action: Action::Keep, radius: 5.0, x: 50.0, y: 50.0, points: vec![] }
    }
}

const RADIUS: ControlSpec = ControlSpec { id: "merge.brushRadius", label: "Radius (%)", min: 1.0, max: 50.0, default: 5.0, ..BRACKET };
const X: ControlSpec = ControlSpec { id: "merge.brushX", label: "Horizontal (%)", max: 100.0, default: 50.0, ..BRACKET };
const Y: ControlSpec = ControlSpec { id: "merge.brushY", label: "Vertical (%)", ..X };

impl Brush {
    fn finish(&mut self, opts: &mut MergeDialog) {
        if !self.points.is_empty() {
            opts.strokes.push(Stroke {
                source: self.source,
                action: self.action,
                radius: self.radius as f32 / 100.0,
                points: std::mem::take(&mut self.points),
            });
        }
    }

    pub(super) fn controls(&mut self, ui: &mut egui::Ui, opts: &mut MergeDialog, n: usize, name: impl Fn(usize) -> String) {
        let on = ui.checkbox(&mut self.enabled, tr("Source brush"));
        crate::widgets::register(ui, "merge.sourceBrush", on.rect);
        if self.enabled {
            let combo = crate::widgets::combo_box("brushSource").width(190.0).selected_text(name(self.source)).show_ui(ui, |ui| {
                for i in 1..=n {
                    ui.add_enabled_ui(Some(i) != opts.dark_frame && !opts.disabled.contains(&i), |ui| {
                        ui.selectable_value(&mut self.source, i, name(i))
                    });
                }
            });
            crate::widgets::name_combo(&combo.response, tr("Brush source"));
            ui.horizontal(|ui| {
                ui.radio_value(&mut self.action, Action::Keep, tr("Keep"));
                ui.radio_value(&mut self.action, Action::Exclude, tr("Exclude"));
            });
            num(ui, &RADIUS, &mut self.radius);
            ui.label(tr("Drag on the preview or place a dab by position."));
            num(ui, &X, &mut self.x);
            num(ui, &Y, &mut self.y);
            if ui.button(tr("Place dab")).clicked() {
                self.points = vec![[self.x as f32 / 100.0, self.y as f32 / 100.0]];
                self.finish(opts);
            }
        } else {
            self.points.clear();
        }
        if !opts.strokes.is_empty() {
            ui.label(tr_format!("{} brush strokes", opts.strokes.len()));
            if ui.button(tr("Undo last stroke")).clicked() {
                opts.strokes.pop();
            }
        }
    }

    pub(super) fn paint(&mut self, opts: &mut MergeDialog, ui: &egui::Ui, resp: &egui::Response, img: egui::Rect) {
        let t = crate::theme::Tokens::get(ui.ctx());
        let painter = ui.painter_at(resp.rect.intersect(img));
        let radius = img.width().min(img.height()) * self.radius as f32 / 100.0;
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        if let Some(q) = resp.interact_pointer_pos().or_else(|| resp.hover_pos())
            && img.contains(q)
            && resp.rect.contains(q)
        {
            painter.circle_stroke(q, radius, egui::Stroke::new(2.0, t.canvas));
            painter.circle_stroke(q, radius, egui::Stroke::new(1.0, t.text));
            if resp.dragged() || resp.clicked() {
                let pt = [(q.x - img.left()) / img.width(), (q.y - img.top()) / img.height()];
                if self.points.last() != Some(&pt) {
                    self.points.push(pt);
                }
            }
        }
        for &[x, y] in &self.points {
            painter.circle_filled(img.min + egui::vec2(x * img.width(), y * img.height()), radius, t.accent.gamma_multiply(0.4));
        }
        if resp.drag_stopped() || resp.clicked() {
            self.finish(opts);
        }
    }
}
