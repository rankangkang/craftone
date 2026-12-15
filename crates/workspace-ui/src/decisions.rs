//! Decision keys. The host paints its shared vector glyphs in the returned
//! rectangles and supplies the existing keyboard-accessible star widget.
use super::{Palette, material};
use egui::{Color32, Rect, Response, Ui, vec2};
use lightcraft_workspace_api::{Flag, Label, Mark, Marks};

pub struct Button {
    pub response: Response,
    pub glyph: Rect,
    pub ink: Color32,
    pub value: Mark,
}

pub fn flags(ui: &mut Ui, t: &Palette, m: Marks, labels: [&str; 3]) -> [Button; 3] {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.;
        std::array::from_fn(|i| {
            let flag = [Flag::Pick, Flag::None, Flag::Reject][i];
            let on = !m.mixed_flags && m.flag == flag;
            let (_, resp) = ui.allocate_exact_size(vec2(25., 24.), egui::Sense::click());
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, resp.enabled(), on, labels[i]));
            let center = material::bank_key(ui, t, &resp, material::Join::at(i, 3), on);
            Button {
                response: resp.on_hover_text(labels[i]),
                glyph: Rect::from_center_size(center, vec2(16., 16.)),
                ink: if on { t.accent } else { t.text_label },
                value: Mark::Flag(if on { Flag::None } else { flag }),
            }
        })
    })
    .inner
}
pub fn label(ui: &mut Ui, t: &Palette, m: Marks, color: Label, name: &str, fill: Color32) -> Button {
    let on = m.label == Some(color);
    let (r, response) = ui.allocate_exact_size(vec2(24., 26.), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, response.enabled(), on, name));
    let tile = Rect::from_center_size(r.center(), vec2(11., 11.));
    ui.painter().rect_filled(tile, 2, fill);
    ui.painter().rect_stroke(
        tile.expand(2.),
        2,
        egui::Stroke::new(if on { 2. } else { 1. }, if on || response.hovered() || response.has_focus() { t.text } else { t.divider }),
        egui::StrokeKind::Inside,
    );
    Button { response: response.on_hover_text(name), glyph: tile, ink: t.field, value: Mark::Label((!on).then_some(color)) }
}
