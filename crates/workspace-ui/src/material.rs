//! Workspace key faces and keyboard focus.
use super::Palette;
use egui::{Color32, Pos2, Rect, Response, Stroke, StrokeKind, Ui, pos2, vec2};
pub fn signal(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode { Color32::from_rgb(255, 175, 88) } else { Color32::from_rgb(134, 59, 10) }
}

/// One light source for the title rail, key faces and fader caps.
pub fn ramp(r: Rect, top: Color32, bottom: Color32) -> egui::Shape {
    let mut mesh = egui::Mesh::default();
    for (y, color) in [(r.top(), top), (r.bottom(), bottom)] {
        mesh.colored_vertex(pos2(r.left(), y), color);
        mesh.colored_vertex(pos2(r.right(), y), color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(2, 1, 3);
    egui::Shape::mesh(mesh)
}

/// Neighbouring keys share a seam. The left key supplies its full right
/// edge, the next key starts its face immediately after it.
#[derive(Clone, Copy)]
pub struct Join {
    first: bool,
    last: bool,
}

impl Join {
    pub fn at(index: usize, count: usize) -> Self {
        Self { first: index == 0, last: index + 1 == count }
    }
    fn corners(self, r: u8) -> egui::CornerRadius {
        let l = if self.first { r } else { 0 };
        let r = if self.last { r } else { 0 };
        egui::CornerRadius { nw: l, sw: l, ne: r, se: r }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Travel {
    Up,
    Latched,
    Held,
}

pub fn key_face(rect: Rect, face: Color32, edge: Color32, pressed: bool) -> egui::Shape {
    bank_face(rect, face, edge, Join::at(0, 1), if pressed { Travel::Held } else { Travel::Up })
}

fn bank_face(rect: Rect, face: Color32, edge: Color32, join: Join, travel: Travel) -> egui::Shape {
    use egui::{Shape, epaint::RectShape};
    let mut layers = Vec::with_capacity(9);
    let (wall, inset) = match travel {
        Travel::Up => (1.25, 0.),
        Travel::Latched => (0.35, 0.65),
        Travel::Held => (0., 1.),
    };
    let raised = travel == Travel::Up;
    let outer = join.corners(3);
    let inner = join.corners(2);
    if raised {
        let shadow = rect.translate(vec2(0., 1.5));
        layers.push(Shape::Rect(RectShape::filled(shadow, outer, Color32::from_black_alpha(57)).with_blur_width(4.)));
        layers.push(Shape::Rect(RectShape::filled(rect.translate(vec2(0., 0.75)), outer, Color32::from_black_alpha(70)).with_blur_width(1.25)));
    }
    layers.push(Shape::rect_filled(rect, outer, edge));
    let mut panel = rect.shrink(0.85);
    if !join.first {
        panel.min.x = rect.left();
    }
    layers.push(Shape::rect_filled(panel, inner, face.lerp_to_gamma(edge, 0.64)));
    panel.min.y += inset;
    panel.max.y -= wall;
    let top = if raised { face.lerp_to_gamma(Color32::WHITE, 0.085) } else { face.lerp_to_gamma(edge, 0.55) };
    let bottom = if raised { face.lerp_to_gamma(Color32::BLACK, 0.12) } else { face.lerp_to_gamma(Color32::WHITE, 0.075) };
    layers.push(Shape::rect_filled(panel, inner, bottom));
    let mut band = panel;
    band.max.y -= 1.;
    band.min.y += 0.55;
    if join.first {
        band.min.x += 0.55;
    }
    if join.last {
        band.max.x -= 0.55;
    }
    layers.push(ramp(band, top, bottom));
    let mut highlight = panel;
    highlight.max.y = panel.top() + 0.8;
    if join.first {
        highlight.min.x += 1.4;
    }
    if join.last {
        highlight.max.x -= 1.4;
    }
    if raised {
        layers.push(Shape::rect_filled(highlight, 0, Color32::from_white_alpha(58)));
        for x in [panel.left(), panel.right() - 0.7] {
            let strip = Rect::from_min_size(pos2(x, panel.top() + 1.), vec2(0.7, panel.height() * 0.48));
            layers.push(ramp(strip, Color32::from_white_alpha(28), Color32::TRANSPARENT));
        }
    } else {
        highlight.max.y += 1.6;
        layers.push(ramp(highlight, Color32::from_black_alpha(95), Color32::TRANSPARENT));
    }
    Shape::Vec(layers)
}

pub fn bank_key(ui: &Ui, t: &Palette, resp: &Response, join: Join, active: bool) -> Pos2 {
    let held = resp.is_pointer_button_down_on();
    let travel = if held {
        Travel::Held
    } else if active {
        Travel::Latched
    } else {
        Travel::Up
    };
    let fill = if active || held { t.tool_active } else { t.button };
    let fill = if resp.hovered() && !held { fill.lerp_to_gamma(t.text, 0.05) } else { fill };
    ui.painter().add(bank_face(resp.rect, fill, t.divider, join, travel));
    key_edges(ui, t, resp, false);
    resp.rect.center()
        + vec2(
            0.,
            if held {
                0.6
            } else if active {
                0.15
            } else {
                -0.6
            },
        )
}

pub fn segment(ui: &Ui, t: &Palette, resp: &Response, label: &str, active: bool, join: Join) {
    let r = resp.rect;
    let center = bank_key(ui, t, resp, join, active);
    let p = ui.painter();
    let ink = if !resp.enabled() {
        t.text_disabled
    } else if active {
        t.text
    } else {
        t.text_label
    };
    let small = r.height() < 26.;
    let size = if small { 11.5 } else { 12. };
    let font = if active { t.semibold(size) } else { t.font(size) };
    let text_width = p.layout_no_wrap(label.to_string(), font.clone(), ink).size().x;
    let inline = r.width() >= text_width + 17.;
    let g = crate::one_line(p, label, font, ink, (r.width() - if inline { 17. } else { 5. }).max(1.));
    if g.elided {
        resp.clone().on_hover_text(label);
    }
    let on = active || resp.is_pointer_button_down_on();
    let at = if inline {
        lamp(ui, t, center - vec2(g.size().x * 0.5 + 3., 0.), on);
        center + vec2(5., 0.)
    } else {
        p.circle_filled(pos2(center.x, r.bottom() - 3.), 1.45, if on { signal(ui) } else { t.divider });
        center - vec2(0., 1.)
    };
    p.galley(at - g.size() / 2., g, ink);
}

pub fn key_edges(ui: &Ui, t: &Palette, response: &Response, on: bool) {
    let rect = response.rect;
    let p = ui.painter();
    if on {
        let x = rect.center().x;
        p.hline(x - 7.0..=x + 7.0, rect.bottom() - 2., Stroke::new(2.0, signal(ui)));
    }
    if response.has_focus() {
        p.rect_stroke(rect.shrink(1.), 2, Stroke::new(1.5, t.text), StrokeKind::Inside);
    }
}

pub fn lamp(ui: &Ui, t: &Palette, at: Pos2, on: bool) {
    let p = ui.painter();
    p.circle_filled(at + vec2(0., 0.55), 3., Color32::from_white_alpha(36));
    p.circle_filled(at, 3., t.divider.lerp_to_gamma(t.button, 0.23));
    if on {
        let light = primary_face();
        p.circle_filled(at, 5.7, light.gamma_multiply(0.06));
        p.circle_filled(at, 3.8, light.gamma_multiply(0.19));
        p.circle_filled(at, 2.0, light);
        p.circle_filled(at - vec2(0.25, 0.45), 1.25, light.lerp_to_gamma(Color32::WHITE, 0.52));
        p.circle_filled(at - vec2(0.45, 0.75), 0.52, Color32::WHITE);
    } else {
        p.circle_filled(at + vec2(0., 0.3), 1.9, t.button.lerp_to_gamma(t.divider, 0.4));
    }
}
pub fn primary_face() -> Color32 {
    Color32::from_rgb(251, 145, 60)
}
pub fn primary_ink() -> Color32 {
    Color32::from_gray(25)
}
/// Mode banks put the indicator under the legend. The full switch including
/// the lamp remains a single keyboard and pointer target.
pub fn mode_key(ui: &Ui, t: &Palette, resp: &Response, label: &str, active: bool, join: Join) {
    let mut face = resp.clone();
    face.rect.max.y -= 6.;
    let center = bank_key(ui, t, &face, join, active);
    let ink = if !resp.enabled() {
        t.text_disabled
    } else if active {
        t.text
    } else {
        t.text_label
    };
    let font = if active { t.semibold(12.5) } else { t.font(12.5) };
    let g = crate::one_line(ui.painter(), label, font, ink, (face.rect.width() - 6.).max(1.));
    if g.elided {
        resp.clone().on_hover_text(label);
    }
    ui.painter().galley(center - g.size() / 2., g, ink);
    lamp(ui, t, pos2(center.x, resp.rect.bottom() - 2.5), active || resp.is_pointer_button_down_on());
}

/// The full-width, keyboard-focusable category row used by Settings and Export.
pub fn page_row(ui: &mut Ui, label: &str, selected: bool) -> Response {
    let t = crate::theme::Tokens::get(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 30.), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, response.enabled(), selected, label.to_owned()));
    let palette = crate::theme::palette(ui, &t);
    if selected || response.hovered() {
        ui.painter().rect_filled(rect, 2., if selected { t.button } else { t.hover });
    }
    if selected {
        ui.painter().rect_filled(egui::Rect::from_min_size(rect.min, vec2(2., rect.height())), 0., t.accent);
    }
    let font = if selected { t.semibold(12.5) } else { t.font(12.5) };
    let galley = crate::one_line(ui.painter(), label, font, t.text_label, rect.width() - 16.);
    let cut = galley.elided;
    ui.painter().galley(rect.left_center() + vec2(10., -galley.size().y / 2.), galley, t.text_label);
    key_edges(ui, &palette, &response, false);
    if cut { response.on_hover_text(label) } else { response }
}
