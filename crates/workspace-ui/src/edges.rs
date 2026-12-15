//! Outer disclosure handles and panel restoration.
use super::{Palette, material};
use egui::{Rect, Sense, Stroke, Ui, Vec2, pos2, vec2};
pub const RAIL: f32 = 10.;
const HANDLE: f32 = 64.;
#[derive(Clone, Copy)]
pub enum Edge {
    Top,
    Left,
    Right,
    Bottom,
}

impl Edge {
    pub fn id(self) -> &'static str {
        match self {
            Self::Top => "workspace:edge:top",
            Self::Bottom => "workspace:edge:bottom",
            Self::Left => "workspace:edge:left",
            Self::Right => "workspace:edge:right",
        }
    }
    pub fn show(self, ui: &mut Ui, t: &Palette, bar: Rect, open: bool, title: &str, action: &str) -> egui::Response {
        let id = self.id();
        let outward = match self {
            Self::Top => Vec2::UP,
            Self::Bottom => Vec2::DOWN,
            Self::Left => Vec2::LEFT,
            Self::Right => Vec2::RIGHT,
        };
        let hit = match self {
            Self::Top | Self::Bottom => {
                Rect::from_center_size(bar.center(), vec2(HANDLE, bar.height() - if matches!(self, Self::Top) { 2. } else { 0. }))
            }
            Self::Left | Self::Right => {
                let center = pos2(bar.center().x + outward.x * (bar.width() - RAIL) * 0.5, bar.center().y);
                ui.painter().rect_filled(Rect::from_center_size(center, vec2(RAIL, bar.height())), 0., t.inset);
                Rect::from_center_size(center, vec2(RAIL, bar.height().min(100.)))
            }
        };
        let r = ui.interact(hit, egui::Id::unique(id), Sense::click());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::DisclosureTriangle, r.enabled(), title));
        ui.ctx().accesskit_node_builder(r.id, |node| {
            node.set_expanded(open);
            node.set_live(egui::accesskit::Live::Polite);
        });
        let ink = if r.hovered() || r.has_focus() { t.accent } else { t.text_dim };
        let c = hit.center();
        let d = if open { outward } else { -outward };
        let v = d.rot90() * 4.;
        ui.painter().add(egui::Shape::convex_polygon(vec![c + d * 3., c - d * 2.5 + v, c - d * 2.5 - v], ink, Stroke::NONE));
        material::key_edges(ui, t, &r, false);
        r.on_hover_text(format!("{action} · {title}"))
    }
}

pub fn focus(ui: &mut Ui, t: &Palette, rect: Rect, restore: bool, label: &str) -> egui::Response {
    let id = "workspace:allPanels";
    let r = ui.interact(rect, egui::Id::unique(id), Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, r.enabled(), label));
    if r.hovered() || restore {
        ui.painter().rect_filled(rect, 4., if r.hovered() { t.hover } else { t.inset });
    }
    let stroke = Stroke::new(1.35, if r.hovered() { t.text } else { t.text_label });
    for x in [-1., 1.] {
        for y in [-1., 1.] {
            let corner = rect.center() + vec2(x, y) * if restore { 2. } else { 6. };
            let d = if restore { 4. } else { -4. };
            ui.painter().add(egui::Shape::line(vec![corner + vec2(x * d, 0.), corner, corner + vec2(0., y * d)], stroke));
        }
    }
    material::key_edges(ui, t, &r, false);
    r.on_hover_text(label)
}
