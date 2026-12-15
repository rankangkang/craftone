//! Mask list, local adjustment sections and the virtualized repair browser.
use crate::{Palette, material, one_line};
use egui::{Color32, Rect, Stroke, Ui, pos2, vec2};
use lightcraft_workspace_api::tools::{Layer, Repair};

pub fn layer_background(ui: &Ui, t: &Palette, item: Layer<'_>) -> Rect {
    let sel = item.selected;
    let width = ui.available_width();
    let full = Rect::from_min_size(ui.cursor().min, vec2(width, 42.));
    ui.painter().rect_filled(
        full,
        0.,
        if sel {
            t.tool_active
        } else if ui.rect_contains_pointer(full) {
            t.hover
        } else {
            t.inset
        },
    );
    if sel {
        ui.painter().rect_filled(Rect::from_min_size(full.min, vec2(2., 42.)), 0., t.accent);
    }

    full
}
pub fn layer_caption(ui: &Ui, t: &Palette, r: Rect, item: Layer<'_>, title: &str, kind: Option<&str>) -> (Rect, Color32) {
    let well = Rect::from_center_size(pos2(r.left() + 30., r.center().y), vec2(44., 31.));
    let sel = item.selected;
    ui.painter().rect_stroke(well, 2., Stroke::new(1., if sel { t.text_label } else { t.text_disabled }), egui::StrokeKind::Outside);
    let ink = if !item.visible {
        t.text_dim
    } else if sel {
        t.text
    } else {
        t.text_label
    };
    let g = one_line(ui.painter(), title, t.semibold(12.5), ink, (r.width() - 85.).max(1.));
    let at = pos2(r.left() + 62., r.center().y - g.size().y / 2. - 7.);
    let name_rect = Rect::from_min_size(at, g.size());
    ui.painter().galley(at, g, ink);
    if let Some(kind) = kind {
        let detail = if item.count > 1 { format!("{kind} +{}", item.count - 1) } else { kind.to_owned() };
        let g = one_line(ui.painter(), &detail, t.font(11.), t.text_dim, (r.width() - 64.).max(1.));
        ui.painter().galley(pos2(at.x, r.center().y + 1.), g, t.text_dim);
    }

    (name_rect, ink)
}
pub struct Component<'a> {
    pub rect: Rect,
    pub center: egui::Pos2,
    pub caption: &'a str,
    pub selected: bool,
    pub index: usize,
    pub multiple: bool,
}
pub fn component(ui: &Ui, t: &Palette, resp: &egui::Response, item: Component<'_>) -> (Option<egui::Pos2>, bool) {
    let Component { rect: r, center, caption, selected, index: i, multiple } = item;
    let width = r.width();
    let ink = if selected { t.text } else { t.text_label };
    let mut icon_at = Some(center + vec2(if i == 0 { 0. } else { 5. }, 0.));
    if width >= 62. {
        let x = r.left() + if i == 0 { 14. } else { 23. };
        let mut left = x + 11.;
        let mut g = one_line(ui.painter(), caption, t.font(12.), ink, r.right() - left - 7.);
        if g.elided && multiple {
            // Keep the operation and readable text in languages with longer tool names.
            icon_at = None;
            left = r.left() + if i == 0 { 7. } else { 16. };
            g = one_line(ui.painter(), caption, t.font(12.), ink, r.right() - left - 7.);
        } else {
            icon_at = Some(pos2(x, center.y));
        }
        ui.painter().galley(pos2(left, center.y - g.size().y / 2.), g, ink);
    }

    if selected {
        material::lamp(ui, t, pos2(r.right() - 5., r.bottom() - 5.), true);
    }
    let keyboard_id = resp.id.with("keyboard-preview");
    if resp.gained_focus() {
        ui.data_mut(|m| m.insert_temp(keyboard_id, !resp.hovered()));
    }

    (icon_at, resp.hovered() || (resp.has_focus() && ui.data(|m| m.get_temp::<bool>(keyboard_id)).unwrap_or(false)))
}
pub fn step_spot(current: Option<usize>, n: usize, next: bool) -> Option<usize> {
    if n == 0 {
        return None;
    }
    Some(if next { current.map_or(0, |i| (i + 1) % n) } else { current.unwrap_or(0).checked_sub(1).unwrap_or(n - 1) })
}
pub fn repair(ui: &mut Ui, t: &Palette, item: Repair, name: &str, selected: bool, texture: Option<(egui::TextureId, egui::Vec2)>) -> egui::Response {
    let q = pos2(item.position[0], item.position[1]);
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 62.), egui::Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, resp.enabled(), selected, name));
    if selected || resp.hovered() || resp.has_focus() {
        ui.painter().rect_filled(r, 0., if selected { t.inset } else { t.hover });
    }
    if let Some(tex) = texture {
        let size = vec2(tex.1.x, tex.1.y);
        let uv_size = vec2(76., 50.) / size * size.max_elem() / 420.;
        let uv_size = uv_size.min(vec2(1., 1.));
        let center = q.clamp(pos2(0., 0.) + uv_size / 2., pos2(1., 1.) - uv_size / 2.);
        ui.painter().image(
            tex.0,
            Rect::from_min_size(r.min + vec2(10., 6.), vec2(76., 50.)),
            Rect::from_center_size(center, uv_size),
            egui::Color32::WHITE,
        );
    }
    ui.painter().text(r.left_center() + vec2(99., 0.), egui::Align2::LEFT_CENTER, name, t.font(13.), if selected { t.accent } else { t.text_label });
    if selected {
        ui.painter().vline(r.left() + 1., r.y_range(), egui::Stroke::new(2., t.accent));
    }

    resp
}
pub const MASK_SECTIONS: &[(&str, &[&str])] = &[
    ("Light", &["exposure", "contrast", "highlights", "shadows", "whites", "blacks"]),
    ("Color", &["temp", "tint", "hue", "saturation"]),
    ("Effects", &["texture", "clarity", "dehaze"]),
    ("Detail", &["sharpness", "sharpen_radius", "sharpen_masking", "nr_luminance", "nr_color", "noise", "moire", "defringe"]),
];
