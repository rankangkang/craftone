//! Instrument surfaces. Only chrome reads these colours. The proofing and
//! display pipelines keep their own surround and colour transforms.
use crate::theme::Tokens;
use egui::{Color32, Pos2, Rect, Response, Stroke, StrokeKind, Ui, pos2, vec2};

pub(crate) fn surround(ui: &Ui) -> Color32 {
    Color32::from_gray(if ui.visuals().dark_mode { 46 } else { 184 })
}

fn signal(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode { Color32::from_rgb(255, 175, 88) } else { Color32::from_rgb(134, 59, 10) }
}

/// One light source for the title rail, key faces and fader caps.
pub(crate) fn ramp(r: Rect, top: Color32, bottom: Color32) -> egui::Shape {
    let mut mesh = egui::Mesh::default();
    for (y, color) in [(r.top(), top), (r.bottom(), bottom)] {
        mesh.colored_vertex(pos2(r.left(), y), color);
        mesh.colored_vertex(pos2(r.right(), y), color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(2, 1, 3);
    egui::Shape::mesh(mesh)
}

pub(crate) fn rail(ui: &Ui, r: Rect, t: &Tokens) {
    let p = ui.painter();
    p.add(ramp(r, t.chrome.lerp_to_gamma(t.text, 0.034), t.chrome));
    p.hline(r.x_range(), r.top(), Stroke::new(1., t.button));
    p.hline(r.x_range(), r.bottom(), Stroke::new(1., t.divider));
}

/// Neighbouring keys share a seam. The left key supplies its full right
/// edge, the next key starts its face immediately after it.
#[derive(Clone, Copy)]
pub(crate) struct Join {
    first: bool,
    last: bool,
}

impl Join {
    pub(crate) fn at(index: usize, count: usize) -> Self {
        Self { first: index == 0, last: index + 1 == count }
    }
    fn corners(self, r: u8) -> egui::CornerRadius {
        let l = if self.first { r } else { 0 };
        let r = if self.last { r } else { 0 };
        egui::CornerRadius { nw: l, sw: l, ne: r, se: r }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Travel {
    Up,
    Latched,
    Held,
}

pub(crate) fn key_face(rect: Rect, face: Color32, edge: Color32, pressed: bool) -> egui::Shape {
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

pub(crate) fn bank_key(ui: &Ui, t: &Tokens, resp: &Response, join: Join, active: bool) -> Pos2 {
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

pub(crate) fn segment(ui: &Ui, t: &Tokens, resp: &Response, label: &str, active: bool, join: Join) {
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
    let g = crate::widgets::one_line(p, label, font, ink, (r.width() - if inline { 17. } else { 5. }).max(1.));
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

pub(crate) fn key_edges(ui: &Ui, t: &Tokens, response: &Response, on: bool) {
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

pub(crate) fn lamp(ui: &Ui, t: &Tokens, at: Pos2, on: bool) {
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
pub(crate) fn fader(ui: &Ui, center: Pos2, t: &Tokens, focused: bool, changed: bool, enabled: bool) {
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

/// The shared popup, form and tab styles change together with the host theme.
pub(crate) fn sync_style(ctx: &egui::Context, kind: crate::theme::ThemeKind) {
    let key = egui::Id::unique("workspace-form-style");
    if ctx.data(|d| d.get_temp::<crate::theme::ThemeKind>(key)) == Some(kind) {
        return;
    }
    let mut t = Tokens::for_kind(kind);
    let dark = kind.is_dark();
    let pair = |a: u32, b: u32| {
        let n = if dark { a } else { b };
        Color32::from_rgb((n >> 16) as u8, (n >> 8) as u8, n as u8)
    };
    t.chrome = pair(0x2b2b2b, 0xe8e7df);
    t.inset = pair(0x1c1d1f, 0xd2d0c9);
    t.field = pair(0x151618, 0xf4f2ea);
    t.field_border = pair(0x717474, 0x747269);
    t.divider = pair(0x111214, 0x87857c);
    t.button = pair(0x414445, 0xece9df);
    t.pressed = pair(0x212225, 0xb8b6ac);
    t.tool_active = pair(0x202123, 0xc6c4bc);
    t.hover = pair(0x484b4e, 0xf4f1e6);
    t.accent = pair(0xffa257, 0x723409);
    t.text = pair(0xf5f2e9, 0x232421);
    t.text_label = pair(0xdcddde, 0x373832);
    t.text_dim = pair(0xadb0b5, 0x52554e);
    t.cell = pair(0x303030, 0xc6c6c6);
    t.cell_selected = pair(0x444444, 0xdedede);
    t.grid_bg = pair(0x1c1c1c, 0xbcbcbc);
    t.ring_active = pair(0xe4e4e4, 0x404040);
    t.top_bar_h = 36.;
    t.slider_row_h = 36.;
    t.track = pair(0x949893, 0x5a5b57);
    // Preserve the alternative theme choices as distinct chassis finishes.
    match kind {
        crate::theme::ThemeKind::Midnight => {
            t.chrome = Color32::from_gray(25);
            t.inset = Color32::from_gray(18);
            t.button = Color32::from_gray(51);
            t.field = Color32::from_gray(12);
        }
        crate::theme::ThemeKind::Silver => {
            t.chrome = Color32::from_gray(223);
            t.inset = Color32::from_gray(204);
            t.button = Color32::from_gray(241);
            t.field = Color32::from_gray(248);
        }
        _ => {}
    }
    t.icon = t.text_label;
    t.button_border = t.divider;
    t.text_disabled = pair(0x909298, 0x6e706c);
    t.ring_selected = pair(0xa8a8a8, 0x525252);
    t.pick = t.accent;
    t.section_h = 30.;
    t.film_h = 118.;
    ctx.data_mut(|d| d.insert_temp(egui::Id::NULL, t));

    ctx.all_styles_mut(|s| {
        let v = &mut s.visuals;
        v.window_fill = t.chrome;
        v.panel_fill = t.chrome;
        v.override_text_color = Some(t.text_label);
        v.extreme_bg_color = t.field;
        v.selection.stroke = Stroke::new(1., t.accent);
        v.window_corner_radius = egui::CornerRadius::same(4);
        v.menu_corner_radius = egui::CornerRadius::same(4);
        v.window_stroke = Stroke::new(1.0, t.divider);
        v.selection.bg_fill = t.tool_active;
        v.faint_bg_color = t.inset;
        s.text_styles.insert(egui::TextStyle::Button, t.font(12.5));
        v.text_edit_bg_color = Some(t.field);
        let w = &mut v.widgets;
        w.inactive.bg_fill = t.button;
        w.inactive.weak_bg_fill = t.button;
        w.hovered.bg_fill = t.hover;
        w.active.bg_fill = t.pressed;
        w.inactive.bg_stroke = Stroke::new(1.0, t.divider);
        w.open.bg_fill = t.tool_active;
        w.open.weak_bg_fill = t.tool_active;
        w.active.weak_bg_fill = t.pressed;
        w.hovered.weak_bg_fill = t.hover;
        w.noninteractive.bg_stroke = Stroke::new(1.0, t.divider);
        w.hovered.bg_stroke = Stroke::new(1.0, t.text_label);
        for state in [&mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
            state.corner_radius = egui::CornerRadius::same(3);
        }
    });
    ctx.data_mut(|d| d.insert_temp(key, kind));
}

pub(crate) fn primary_face() -> Color32 {
    Color32::from_rgb(251, 145, 60)
}
pub(crate) fn primary_ink() -> Color32 {
    Color32::from_gray(25)
}
pub(crate) fn mat_ink(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode { Color32::from_gray(231) } else { Color32::from_gray(31) }
}

/// The same full-width, keyboard-focusable list in Settings and Export.
pub(crate) fn page_row(ui: &mut Ui, label: &str, selected: bool) -> Response {
    let t = Tokens::get(ui.ctx());
    let label = crate::i18n::tr(label);
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.), egui::Sense::click());
    crate::widgets::announce_selected(&resp, label, selected);
    let p = ui.painter();
    if selected || resp.hovered() {
        p.rect_filled(r, 2., if selected { t.button } else { t.hover });
    }
    if selected {
        p.rect_filled(Rect::from_min_size(r.min, vec2(2., r.height())), 0., t.accent);
    }
    let font = if selected { t.semibold(12.5) } else { t.font(12.5) };
    let g = crate::widgets::one_line(p, label, font, t.text_label, r.width() - 16.);
    let cut = g.elided;
    p.galley(r.left_center() + vec2(10., -g.size().y / 2.), g, t.text_label);
    key_edges(ui, &t, &resp, false);
    if cut { resp.on_hover_text(label) } else { resp }
}

/// Mode banks put the indicator under the legend. The full switch including
/// the lamp remains a single keyboard and pointer target.
pub(crate) fn mode_key(ui: &Ui, t: &Tokens, resp: &Response, label: &str, active: bool, join: Join) {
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
    let g = crate::widgets::one_line(ui.painter(), label, font, ink, (face.rect.width() - 6.).max(1.));
    if g.elided {
        resp.clone().on_hover_text(label);
    }
    ui.painter().galley(center - g.size() / 2., g, ink);
    lamp(ui, t, pos2(center.x, resp.rect.bottom() - 2.5), active || resp.is_pointer_button_down_on());
}

/// An engraved rule ties a section title to its actions. Keep short and
/// translated headings on the same baseline without running under controls.
pub(crate) fn rule(ui: &Ui, t: &Tokens, left: f32, right: f32, y: f32) {
    if right - left < 12. {
        return;
    }
    let p = ui.painter();
    p.hline(left..=right, y + 1., Stroke::new(1., t.chrome.lerp_to_gamma(Color32::WHITE, 0.075)));
    p.hline(left..=right, y, Stroke::new(1., t.divider.lerp_to_gamma(t.chrome, 0.25)));
}
