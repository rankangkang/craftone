//! Compact parameter rows. The host supplies the SDK text editor and translations.
//! Pointer positions stay normalized until the engine adapter applies its scale.
use crate::{
    Palette,
    material::{key_face, signal},
};
use egui::{Align2, Color32, Id, Pos2, Rect, Response, Sense, Stroke, Ui, pos2, vec2};
use lightcraft_workspace_api::edit::{Input, Motion, Parameter};

fn layout(ui: &mut Ui, t: &Palette, label: &str, height: f32) -> (Rect, Rect, Rect, Rect) {
    let w = ui.available_width();
    let label_width = (w * 0.25).clamp(68., 94.);
    let inline = w - label_width - 98.0 >= 76.0 && ui.painter().layout_no_wrap(label.into(), t.font(12.5), t.text_label).size().x <= label_width;
    let height = if inline { if ui.ctx().content_rect().height() >= 860. { 32. } else { 28. } } else { height.max(46.) };
    let (row, _) = ui.allocate_exact_size(vec2(w, height), egui::Sense::hover());
    if inline {
        let cy = row.center().y;
        let label = Rect::from_min_size(pos2(row.left() + 12.0, cy - 10.0), vec2(label_width, 20.0));
        let value = Rect::from_min_size(pos2(row.right() - 86.0, cy - 10.0), vec2(58.0, 20.0));
        let track = Rect::from_min_max(pos2(label.right() + 10.0, cy - 12.0), pos2(value.left() - 10.0, cy + 12.0));
        return (row, label, track, value);
    }
    let label = Rect::from_min_size(pos2(row.left() + 24.0, row.top() + 4.0), vec2((w - 46.0).max(1.0), 18.0));
    let track = Rect::from_min_max(pos2(label.left(), row.top() + 23.0), pos2(label.right(), row.top() + 39.0));
    let value = Rect::from_min_max(pos2(label.right() - 64.0, label.top()), label.max);
    let label = Rect::from_min_max(label.min, pos2((value.left() - 4.).max(label.left()), label.bottom()));
    (row, label, track, value)
}
fn lerp(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}
fn paint_track(ui: &Ui, rect: Rect, stops: Option<&[Color32]>, t: &Palette, plain: Color32) {
    let p = ui.painter();
    let y = rect.center().y;
    {
        let bed = Rect::from_center_size(rect.center(), vec2(rect.width() + 2., 4.));
        p.rect_filled(bed.translate(vec2(0., 1.)), 2., t.button);
        p.rect_filled(bed, 2., t.divider);
    }
    let h = 0.65;
    if let Some(stops) = stops {
        // gradient: segments between stops
        let n = stops.len().max(2) - 1;
        let steps = 48;
        for i in 0..steps {
            let (a, b) = (i as f32 / steps as f32, (i + 1) as f32 / steps as f32);
            let seg = (a * n as f32).floor() as usize;
            let local = a * n as f32 - seg as f32;
            let c = lerp(stops[seg.min(n)], stops[(seg + 1).min(n)], local);
            let x0 = rect.left() + rect.width() * a;
            let x1 = rect.left() + rect.width() * b;
            p.rect_filled(Rect::from_min_max(pos2(x0, y - h - 0.5), pos2(x1 + 0.5, y + h + 0.5)), 0.0, c);
        }
    } else {
        p.rect_filled(Rect::from_min_max(pos2(rect.left(), y - h), pos2(rect.right(), y + h)), 1.0, plain);
    }
    for index in 0..=4 {
        let x = rect.left() + rect.width() * index as f32 / 4.;
        let len = if index == 2 { 4. } else { 3. };
        p.vline(x, y + 2.0..=y + 2.0 + len, Stroke::new(0.9, t.text_dim.lerp_to_gamma(t.chrome, 0.20)));
    }
}
pub fn fader(ui: &Ui, center: Pos2, t: &Palette, focused: bool, changed: bool, enabled: bool) {
    let cap = Rect::from_center_size(center, vec2(10.0, 17.0));
    let p = ui.painter();
    p.add(key_face(cap, t.button.lerp_to_gamma(t.text, 0.08), if focused { t.text } else { t.divider }, false));
    p.hline(cap.x_range().shrink(2.), cap.top() + 2., Stroke::new(0.8, t.text_dim));
    let color = if !enabled {
        t.text_disabled
    } else if focused || changed {
        signal(ui)
    } else {
        t.text_label
    };
    p.hline(cap.x_range().shrink(2.), center.y, Stroke::new(1.35, color));
}
fn readout(ui: &Ui, t: &Palette, g: &Row, shown: &str, value: f64) {
    let spec = g.spec;
    let value_rect = g.value_rect;
    let enabled = spec.enabled;
    let value_resp = &g.value_response;
    let row = g.area;
    let text_c = if enabled { t.text_label } else { t.text_disabled };
    let p = ui.painter();
    let pad = {
        let active = value_resp.has_focus() || value_resp.hovered();
        if active {
            p.rect_filled(value_rect, 2., t.field);
            p.rect_stroke(value_rect, 2., Stroke::new(1., t.text_dim), egui::StrokeKind::Inside);
        }
        if value_rect.right() < row.right() - 22. {
            let unit = match spec.id {
                "light.exposure" => "EV",
                "wb.temp" if spec.max > 1000. => "K",
                _ => "",
            };
            p.text(value_rect.right_center(), Align2::LEFT_CENTER, unit, t.font(10.5), t.text_dim);
        }
        5.
    };
    let color = if enabled && (value - spec.default).abs() > 1e-12 { t.accent } else { text_c };
    let font = t.semibold(12.);
    p.text(value_rect.right_center() - vec2(pad, 0.), Align2::RIGHT_CENTER, shown, font, color);
}

/// The exact owners of the three automation aliases in a compact row.
#[derive(Clone, Copy, Debug)]
pub struct Parts {
    pub id: Id,
    pub label: Rect,
    pub track: Rect,
    pub value: Rect,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Readout {
    Value,
    Typing,
    Invalid,
}

pub struct Row {
    pub spec: Parameter,
    pub id: Id,
    pub area: Rect,
    pub label: Response,
    pub track: Response,
    pub value_response: Response,
    pub value_rect: Rect,
    pub track_rect: Rect,
}

pub struct Labels<'a> {
    pub caption: &'a str,
    pub spoken: &'a str,
    pub shown: &'a str,
    pub reset: &'a str,
    pub value_hint: &'a str,
    pub reset_name: &'a str,
    pub value_name: &'a str,
}

pub struct Style<'a> {
    pub palette: &'a Palette,
    pub height: f32,
    pub plain: Color32,
    pub stops: Option<&'a [Color32]>,
}

pub fn row(ui: &mut Ui, style: &Style<'_>, id: Id, spec: Parameter, labels: Labels<'_>) -> Row {
    let (area, label_rect, track_rect, value_rect) = layout(ui, style.palette, labels.caption, style.height);
    if crate::form::measuring(ui) {
        // Speculative layout publishes geometry only: no live focus stop, AccessKit node or input owner.
        let inert = ui.response();
        return Row { spec, id, area, label: inert.clone(), track: inert.clone(), value_response: inert, value_rect, track_rect };
    }
    let sense = if spec.enabled { Sense::click_and_drag() } else { Sense::hover() };
    let options = egui::InteractOptions { enabled: spec.enabled, ..Default::default() };
    let mut hit = track_rect.expand2(vec2(8., 2.));
    // In a two-line row the expanded track must never claim a readout press.
    if track_rect.top() >= value_rect.bottom() {
        hit.min.y = hit.min.y.max(value_rect.bottom() + 1.);
    }
    let track = ui.interact_opt(hit, id, sense, options);
    track.widget_info(|| egui::WidgetInfo::slider(spec.enabled, spec.value, labels.spoken));
    ui.ctx().accesskit_node_builder(id, |node| {
        node.set_min_numeric_value(spec.min);
        node.set_max_numeric_value(spec.max);
        node.set_numeric_value_step(spec.step);
        node.set_value(labels.shown.to_owned());
        if spec.enabled {
            node.add_action(egui::accesskit::Action::Increment);
            node.add_action(egui::accesskit::Action::Decrement);
        }
    });
    let label = ui.interact_opt(label_rect, id.with("label"), if spec.enabled { Sense::click() } else { Sense::hover() }, options);
    let label = if spec.enabled { label.on_hover_text(labels.reset) } else { label };
    let value = ui.interact_opt(value_rect, id.with("value"), sense, options);
    let value_response = if spec.enabled { value.on_hover_text(labels.value_hint) } else { value };
    label.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, label.enabled(), labels.reset_name));
    value_response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, value_response.enabled(), labels.value_name));
    let row = Row { spec, id, area, label, track, value_response, value_rect, track_rect };
    if spec.enabled && !row.track.dragged() && row.track.hover_pos().is_some_and(|p| row.on_thumb(p)) {
        row.track.clone().on_hover_text(labels.reset);
    }
    row
}

impl Row {
    pub fn parts(&self) -> Parts {
        Parts { id: self.id, label: self.label.rect, track: self.track_rect, value: self.value_rect }
    }
    pub fn typing_id(&self) -> Id {
        self.id.with("typing")
    }
    fn on_thumb(&self, p: Pos2) -> bool {
        (p.x - self.track_rect.left() - self.spec.position as f32 * self.track_rect.width()).abs() <= 8.
    }
    fn position(&self, x: f32) -> f64 {
        f64::from((x - self.track_rect.left()) / self.track_rect.width().max(1.)).clamp(0., 1.)
    }

    /// Read only the real pass. Text entry and scrubbing share the value hit area.
    pub fn input(&self, ui: &mut Ui, typing: bool) -> Input {
        let mut out = Input::default();
        if !self.spec.enabled || !ui.is_enabled() || ui.is_sizing_pass() {
            return out;
        }
        let resp = &self.track;
        let value = &self.value_response;
        let anchor = self.id.with("drag-origin");
        let scrub = self.id.with("scrub-pos");
        let cancelled = self.id.with("cancelled");
        let held = resp.dragged() || value.dragged();
        let released = resp.drag_stopped() || value.drag_stopped();
        if held && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            ui.data_mut(|d| {
                d.insert_temp(cancelled, true);
                d.remove::<f64>(scrub);
            });
            out.cancel = true;
            return out;
        }
        if ui.data(|d| d.get_temp::<bool>(cancelled)).is_some() {
            if !held || resp.drag_started() || value.drag_started() {
                ui.data_mut(|d| d.remove::<bool>(cancelled));
            }
            if released || (held && !resp.drag_started() && !value.drag_started()) {
                return out;
            }
        }
        let (origin, pointer, fine) = ui.input(|i| (i.pointer.press_origin(), i.pointer.interact_pos(), if i.modifiers.shift { 0.1 } else { 1. }));
        let width = self.track_rect.width().max(1.);
        if value.dragged() || value.drag_stopped() {
            let pos = ui.data(|d| d.get_temp::<f64>(scrub));
            let moved = origin.zip(pointer).map(|(a, b)| b.x - a.x).filter(|dx| dx.abs() >= 3.);
            if pos.is_some() || moved.is_some() {
                let dx = if pos.is_some() { if value.dragged() { ui.input(|i| i.pointer.delta().x) } else { 0. } } else { moved.unwrap_or_default() };
                let next = (pos.unwrap_or(self.spec.position) + f64::from(dx / width) * fine).clamp(0., 1.);
                out.begin = pos.is_none();
                out.motion = Some(Motion::Position(next));
                out.end = value.drag_stopped();
                ui.data_mut(|d| {
                    if out.end {
                        d.remove::<f64>(scrub)
                    } else {
                        d.insert_temp(scrub, next);
                    }
                });
                return out;
            }
        } else {
            ui.data_mut(|d| d.remove::<f64>(scrub));
        }
        if typing {
            return out;
        }
        if resp.double_clicked() || self.label.double_clicked() {
            return whole(Motion::Reset);
        }
        if resp.clicked() || resp.drag_started() {
            resp.request_focus();
        }
        out.begin = resp.drag_started();
        out.end = resp.drag_stopped();
        if (resp.dragged() || out.begin)
            && let Some(p) = resp.interact_pointer_pos()
        {
            let origin = origin.unwrap_or(p);
            let (x, pos) = if out.begin {
                let pos = if self.on_thumb(origin) || fine < 1. { self.spec.position } else { self.position(origin.x) };
                (origin.x, pos)
            } else {
                ui.data(|d| d.get_temp::<(f32, f64)>(anchor)).unwrap_or((origin.x, self.spec.position))
            };
            let next = (pos + fine * f64::from((p.x - x) / width)).clamp(0., 1.);
            ui.data_mut(|d| d.insert_temp(anchor, (p.x, next)));
            out.motion = Some(Motion::Position(next));
        } else if resp.clicked()
            && let Some(p) = resp.interact_pointer_pos()
            && !self.on_thumb(p)
        {
            return whole(Motion::Position(self.position(p.x)));
        }
        if out != Input::default() {
            return out;
        }
        let (inc, dec) = crate::layout::accessibility_nudge(ui, resp);
        if inc || dec {
            return whole(Motion::Nudge(if inc { 1. } else { -1. }));
        }
        if ui.rect_contains_pointer(self.area) || resp.has_focus() {
            let n = ui.input_mut(|i| {
                let (mods, step) = if i.modifiers.shift { (egui::Modifiers::SHIFT, 5.) } else { (egui::Modifiers::NONE, 1.) };
                if i.consume_key(mods, egui::Key::ArrowUp) {
                    step
                } else if i.consume_key(mods, egui::Key::ArrowDown) {
                    -step
                } else {
                    0.
                }
            });
            if n != 0. {
                return whole(Motion::Nudge(n));
            }
        }
        out
    }

    pub fn paint(&self, ui: &Ui, style: &Style<'_>, caption: &str, shown: &str, parameter: Parameter, readout_state: Readout) {
        let typing = readout_state != Readout::Value;
        let invalid = readout_state == Readout::Invalid;
        let t = style.palette;
        let p = ui.painter();
        let enabled = self.spec.enabled;
        let changed = (parameter.value - parameter.default).abs() > 1e-12;
        if ui.rect_contains_pointer(self.area) && enabled && !typing {
            p.rect_filled(self.area, 0., t.text.gamma_multiply(0.035));
        }
        let r = self.label.rect;
        let bounds = p.with_clip_rect(r).text(
            r.left_center(),
            Align2::LEFT_CENTER,
            caption,
            t.font(12.5),
            if enabled { t.text_label } else { t.text_disabled },
        );
        if enabled && changed && bounds.right() + 9. < self.track_rect.left() {
            p.circle_filled(bounds.right_center() + vec2(6., 0.), 1.8, t.accent);
        }
        let hovered = self.track.hovered() || self.track.dragged();
        if !typing {
            readout(ui, t, self, shown, parameter.value);
            if enabled && (self.value_response.hovered() || self.value_response.dragged()) {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
        }
        if invalid {
            return;
        }
        let tx = self.track_rect.left() + parameter.position as f32 * self.track_rect.width();
        paint_track(ui, self.track_rect, style.stops, t, style.plain);
        fader(ui, pos2(tx, self.track_rect.center().y), t, self.track.has_focus() || hovered, changed, enabled);
        if hovered {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
    }
}
fn whole(motion: Motion) -> Input {
    Input { begin: true, motion: Some(motion), end: true, cancel: false }
}
