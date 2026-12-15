//! Instrument surfaces. Only chrome reads these colours. The proofing and
//! display pipelines keep their own surround and colour transforms.
use crate::theme::Tokens;
use egui::{Color32, Pos2, Rect, Response, Stroke, Ui, vec2};

pub(crate) fn surround(ui: &Ui) -> Color32 {
    Color32::from_gray(if ui.visuals().dark_mode { 46 } else { 184 })
}

use super::sheet::palette;
use lightcraft_workspace_ui::material;
pub(crate) use material::{Join, key_face, primary_face, primary_ink, ramp, signal};
pub(crate) fn rail(ui: &Ui, r: Rect, t: &Tokens) {
    let p = ui.painter();
    p.add(ramp(r, t.chrome.lerp_to_gamma(t.text, 0.034), t.chrome));
    p.hline(r.x_range(), r.top(), Stroke::new(1., t.button));
    p.hline(r.x_range(), r.bottom(), Stroke::new(1., t.divider));
}

pub(crate) fn bank_key(ui: &Ui, t: &Tokens, resp: &Response, join: Join, active: bool) -> Pos2 {
    material::bank_key(ui, &palette(ui, t), resp, join, active)
}
pub(crate) fn key_edges(ui: &Ui, t: &Tokens, response: &Response, on: bool) {
    material::key_edges(ui, &palette(ui, t), response, on);
}
pub(crate) fn lamp(ui: &Ui, t: &Tokens, at: Pos2, on: bool) {
    material::lamp(ui, &palette(ui, t), at, on);
}
pub(crate) fn segment(ui: &Ui, t: &Tokens, resp: &Response, label: &str, active: bool, join: Join) {
    material::segment(ui, &palette(ui, t), resp, label, active, join);
}
pub(crate) fn mode_key(ui: &Ui, t: &Tokens, resp: &Response, label: &str, active: bool, join: Join) {
    material::mode_key(ui, &palette(ui, t), resp, label, active, join);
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
